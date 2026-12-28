//! Starts and ends the display: panel task, UI task and input polling task.
use super::{
    chunks::{ACCUMULATORS, ChunkBuffers},
    event_loop::{self, UiWindowAdapter},
    page_cache::{PageSlideState, PageSource},
    panel::{self, panel_init, panel_is_initialized},
    perf,
    ui_loop::{LoopConfig, UiLoop, slint_esp_set_rotation},
};
use crate::{
    modules::{
        settings_state::settings_get_device,
        settings_types::{DimmingMode, ScreenRotation},
    },
    remote::{input_router::input_router_poll_stick, remoteinputs::remote_data, sleep_timer::reset_sleep_timer},
    ui::{
        navigation::{ui_navigation_init, ui_navigation_prepare_shutdown},
        slint_window::{get_slint_window, set_slint_window, ui_window_exists},
        ui_local::ui_local,
    },
};
use alloc::{format, rc::Rc, string::String};
use core::{
    ffi::CStr,
    sync::atomic::{AtomicBool, Ordering::SeqCst},
};
use pm_board::{DEBUG_MEMORY, HOR_RES, SHOW_FPS, VER_RES};
use pm_hal::{
    EspResult, Pool, heap,
    sync::{Critical, Semaphore},
    task::{self, TaskConfig, delay_ms},
    time::now_ms,
};
use pm_ui::{
    AppWindow, DisplayTouchPoint, Screen, Theme, UiState,
    slint::{
        ComponentHandle, Model, ModelRc, Rgb8Pixel, Timer, TimerMode, VecModel,
        platform::software_renderer::RenderingRotation,
    },
};

const TAG: &CStr = c"PUBREMOTE-SLINT-DISPLAY";
/// The rotation setting of a running UI has had no effect since the renderer switched to big endian
/// pixels: `slint_esp_set_rotation` in the C++ code only knows the other two pixel types. The new
/// rotation shows after the next start. `true` makes it work at once.
pub const LIVE_ROTATION: bool = false;

/// Height of a full-width chunk. Three short buffers instead of two: this is internal DMA RAM, and
/// there is little of it. The height must be even, or every other chunk would start on an odd row,
/// which these panels show as seams.
pub const CHUNK_LINES: usize = (VER_RES as usize / 30) & !1;

static FIRST_FRAME_COMPLETE: Semaphore = Semaphore::new();
static PANEL_READY: Semaphore = Semaphore::new();
static PREPARED: AtomicBool = AtomicBool::new(false);
/// Waits here from [`display_prepare`] until the UI task takes them.
static CHUNK_BUFFERS: Critical<Option<ChunkBuffers>> = Critical::new(None);

/// `ESP_ERROR_CHECK`: stops the firmware, which restarts it.
#[track_caller]
fn must(result: EspResult, what: &str) {
    if let Err(e) = result {
        panic!("ESP_ERROR_CHECK failed: {e:?} in {what}");
    }
}
fn mem_mark(label: &str) {
    if DEBUG_MEMORY {
        pm_hal::logw!(
            c"PUBREMOTE-MEM",
            "mem {:<18} internal={:6} largest={:6} psram={:8}",
            label,
            heap::free_size(Pool::Internal),
            heap::largest_block(Pool::Internal),
            heap::free_size(Pool::Psram)
        );
    }
}

pub fn display_get_frame_count() -> u32 {
    perf::SLINT_ESP_FRAME_COUNTER.load(SeqCst)
}
pub fn rendering_rotation(rotation: ScreenRotation) -> RenderingRotation {
    match rotation {
        ScreenRotation::R90 => RenderingRotation::Rotate90,
        ScreenRotation::R180 => RenderingRotation::Rotate180,
        ScreenRotation::R270 => RenderingRotation::Rotate270,
        _ => RenderingRotation::NoRotation,
    }
}
pub fn display_set_rotation(rotation: ScreenRotation) {
    if LIVE_ROTATION && panel_is_initialized() {
        slint_esp_set_rotation(rendering_rotation(rotation));
    }
}

ui_local! {
    static TOUCH_POINTS: Rc<VecModel<DisplayTouchPoint>> = Rc::new(VecModel::default());
}
/// Shows the contacts on the display test screen.
fn display_test_touch_points(points: &[(f32, f32)]) {
    let Some(window) = get_slint_window() else { return };
    let ui = window.global::<UiState>();
    if ui.get_screen() != Screen::DisplayTest {
        return;
    }
    let model = TOUCH_POINTS.with(|m| m.clone());
    ui.set_display_test_hardware_input(true);
    ui.set_display_test_points(ModelRc::from(model.clone()));
    let mut coordinates = String::new();
    for (i, &(x, y)) in points.iter().enumerate() {
        let point = DisplayTouchPoint { x, y };
        match model.row_data(i) {
            Some(previous) if previous == point => {}
            Some(_) => model.set_row_data(i, point),
            None => model.push(point),
        }
        coordinates += &format!("{}X {:.0} Y {:.0}", if i > 0 { "\n" } else { "" }, x, y);
    }
    while model.row_count() > points.len() {
        model.remove(model.row_count() - 1);
    }
    // Keep the last coordinates after a release; the circles show only active contacts.
    if !points.is_empty() {
        ui.set_display_test_coordinates(coordinates.into());
    }
}
fn display_first_frame() {
    let preferences = settings_get_device();
    panel::display_set_bl_level(preferences.bl_level);
    panel::display_set_hbm(preferences.dimming_mode == DimmingMode::HbmAlways);
    pm_hal::logi!(c"PUBREMOTE-BOOT", "First frame visible");
    if let Some(window) = get_slint_window() {
        window.global::<UiState>().set_splash_visible(true);
    }
    FIRST_FRAME_COMPLETE.give();
}
fn page_slide_state() -> PageSlideState {
    let Some(window) = get_slint_window() else {
        return PageSlideState { current: -1, outgoing: -1, ..Default::default() };
    };
    let bg = window.global::<Theme>().get_bg();
    PageSlideState {
        available: window.get_native_slide_available(),
        active: window.get_native_slide_active(),
        current: window.get_native_slide_incoming() as i32,
        outgoing: window.get_native_slide_outgoing() as i32,
        incoming_x: window.get_native_slide_incoming_x(),
        outgoing_x: window.get_native_slide_outgoing_x(),
        background: Rgb8Pixel::new(bg.red(), bg.green(), bg.blue()),
    }
}
fn capture_page(screen: i32) {
    let Some(window) = get_slint_window() else { return };
    if let Some(screen) = crate::ui::screen_status::ALL_SCREENS.iter().find(|s| **s as i32 == screen) {
        window.set_native_capture_screen(*screen);
    }
    window.set_native_capture_active(screen >= 0);
}
/// The callbacks and the rotation of the real UI.
pub fn loop_config() -> LoopConfig {
    LoopConfig {
        rotation: rendering_rotation(settings_get_device().screen_rotation),
        touch_release: reset_sleep_timer,
        touch_points: display_test_touch_points,
        first_frame: display_first_frame,
        pages: PageSource { state: page_slide_state, capture: capture_page },
    }
}

fn create_window() -> Rc<UiWindowAdapter> {
    let window = AppWindow::new().unwrap();
    window.set_page_cache_enabled(true);
    set_slint_window(Some(window));
    event_loop::take_adapter().unwrap()
}
fn slint_event_loop() {
    pm_hal::logi!(TAG, "Slint task started");
    let buffers = CHUNK_BUFFERS.with(|b| b.take()).expect("display_prepare was not called");
    // Ordinary frames and cached page rows share the internal SRAM DMA chunks.
    pm_hal::logi!(TAG, "Using internal SRAM chunked rendering mode");
    pm_hal::logi!(TAG, "Initializing Slint ESP platform...");
    event_loop::platform_init();

    pm_hal::logi!(TAG, "Creating AppWindow...");
    mem_mark("pre AppWindow");
    let adapter = create_window();
    mem_mark("post AppWindow");
    ui_navigation_init(pm_hal::system::reset_reason());
    mem_mark("post callbacks");
    panel::display_set_bl_level(0);

    // The feed comes from a Slint timer, which the event loop runs. So if the loop hangs, the feed
    // stops and the watchdog restarts the remote.
    let wdt = task::Wdt::new(c"slint_event_loop");
    let wdt_feed_timer = Timer::default();
    wdt_feed_timer.start(TimerMode::Repeated, core::time::Duration::from_millis(500), move || wdt.feed());

    mem_mark("pre run loop");
    pm_hal::logi!(TAG, "Running Slint window event loop...");
    if let Some(window) = get_slint_window() {
        window.show().unwrap();
    }
    UiLoop::new(adapter, buffers, loop_config()).run();
    // The C++ event loop deletes its own task here, so the cleanup after it never runs and the
    // window stays. `display_deinit` waits a second for it and goes on. Kept: the remote powers
    // off or restarts next, and an earlier power-off would be a visible change.
    core::mem::forget(wdt_feed_timer);
}

#[derive(Default)]
struct FpsOverlay {
    last_ms: i64,
    last_count: u32,
}
impl FpsOverlay {
    /// Frames that were really drawn per second, with the time that they took.
    fn poll(&mut self) {
        let now = now_ms();
        let count = display_get_frame_count();
        let elapsed = now - self.last_ms;
        if self.last_ms != 0 && elapsed < 1000 {
            return;
        }
        // The window is longer than a second because of the poll rate, so scale by its real length.
        let fps = ((count.wrapping_sub(self.last_count) as i64 * 1000 + elapsed / 2) / elapsed.max(1)) as i32;
        let first = self.last_ms == 0;
        (self.last_ms, self.last_count) = (now, count);
        if first {
            return; // Else the frames since boot would count as one second.
        }
        let ms = |us: &core::sync::atomic::AtomicU32| ((us.load(SeqCst) + 500) / 1000) as i32;
        let (prepare, render) = (ms(&perf::SLINT_ESP_PREPARE_US), ms(&perf::SLINT_ESP_RENDER_US));
        let flush = ms(&perf::SLINT_ESP_FLUSH_US);
        let screen = (HOR_RES * VER_RES) as u64;
        let dirty = ((perf::SLINT_ESP_DIRTY_PX.load(SeqCst) as u64 * 100 + screen / 2) / screen) as i32;
        event_loop::invoke_from_event_loop(move || {
            let Some(window) = get_slint_window() else { return };
            let state = window.global::<UiState>();
            state.set_perf_prepare_ms(prepare);
            state.set_perf_render_ms(render);
            state.set_perf_flush_ms(flush);
            state.set_perf_dirty_pct(dirty);
            state.set_fps(fps);
        });
    }
}
fn slint_input_task() {
    let mut overlay = FpsOverlay::default();
    loop {
        if ui_window_exists() {
            let input = remote_data();
            input_router_poll_stick(input.js_x, input.js_y);
            if SHOW_FPS {
                overlay.poll();
            }
        }
        delay_ms(30);
    }
}

fn prepare_panel() {
    must(panel_init(), "panel_init");
    PANEL_READY.give();
}
/// Begins panel setup without starting UI tasks; [`display_init`] joins it.
pub fn display_prepare() {
    if PREPARED.swap(true, SeqCst) {
        return;
    }
    pm_hal::logi!(TAG, "Initializing Slint display wrapper");
    let wanted = VER_RES as usize / 30;
    if wanted != CHUNK_LINES {
        pm_hal::logw!(TAG, "slint_chunk_lines {} is odd; using {} so chunks start on even rows", wanted, CHUNK_LINES);
    }
    pm_hal::logi!(
        TAG,
        "Chunk buffers: {} x {} lines ({} bytes each)",
        ACCUMULATORS,
        CHUNK_LINES,
        HOR_RES as usize * CHUNK_LINES * 2
    );
    // Before the stack of the Slint task, which would split the free memory.
    match ChunkBuffers::new(HOR_RES as usize, CHUNK_LINES) {
        Ok(buffers) => CHUNK_BUFFERS.with(|b| *b = Some(buffers)),
        Err(i) => {
            pm_hal::loge!(TAG, "Failed to allocate chunk buffer {}!", i);
            panic!("no memory for the chunk buffers");
        }
    }
    let config = TaskConfig { name: c"panel_init", stack: 4096, priority: 1, core: None };
    if task::spawn(config, prepare_panel).is_err() {
        prepare_panel();
    }
}
pub fn display_init() {
    display_prepare();
    assert!(PANEL_READY.take(5000), "the panel did not start within 5 s");
    // Menus use about 17 KiB of this in the C++ firmware. The high-water mark can miss overflows by
    // large frames, so see "UI stack sizing" in docs/render-performance.md before shrinking it.
    // Internal SRAM, because flash writes disable the cache that a PSRAM stack needs.
    let config = TaskConfig { name: c"slint_event_loop", stack: 32 * 1024, priority: 20, core: Some(1) };
    must(task::spawn(config, slint_event_loop).map(|_| ()), "slint_event_loop");
    // On core 0, which leaves core 1 to the event loop.
    let config = TaskConfig { name: c"slint_input_task", stack: 2048, priority: 20, core: Some(0) };
    must(task::spawn(config, slint_input_task).map(|_| ()), "slint_input_task");
    // The first frame and the Wi-Fi start both need much internal heap. Do one after the other.
    assert!(FIRST_FRAME_COMPLETE.take(5000), "no frame within 5 s");
}
pub fn display_deinit() {
    pm_hal::logi!(TAG, "Deinit display");
    ui_navigation_prepare_shutdown();
    panel::display_set_bl_level(0);
    if ui_window_exists() {
        // Only the UI task may destroy the window: it owns Slint timers.
        event_loop::quit_event_loop();
        for _ in 0..100 {
            if !ui_window_exists() {
                break;
            }
            delay_ms(10);
        }
        if ui_window_exists() {
            pm_hal::logw!(TAG, "Slint event loop did not exit; leaving the window allocated");
        }
    }
    delay_ms(100);
    panel::panel_deinit();
}
#[cfg(not(target_os = "none"))]
pub mod fake {
    use super::*;
    /// Undoes [`display_prepare`] for the next test.
    pub fn reset() {
        PREPARED.store(false, SeqCst);
        CHUNK_BUFFERS.with(|b| b.take());
        PANEL_READY.take(0);
        FIRST_FRAME_COMPLETE.take(0);
        panel::fake::reset();
    }
}
