//! Starts the display: panel task, UI task and stick navigation task.
use crate::display::{
    chunks::{ACCUMULATORS, ChunkBuffers},
    event_loop::{self, UiWindowAdapter},
    frames::FrameBuffers,
    page_cache::{MenuLook, PageSlideState, PageSource},
    panel::{self, panel_is_initialized},
    perf,
    touch::run_touch,
    ui_loop::{Buffers, LoopConfig, UiLoop, slint_esp_set_rotation},
};
use crate::ui::{
    device_preferences::apply_panel_geometry,
    navigation::ui_navigation_init,
    slint_window::{get_slint_window, set_slint_window, ui_window_exists},
    ui_local::ui_local,
};
use alloc::{format, rc::Rc, string::String};
use core::{
    ffi::CStr,
    sync::atomic::{AtomicBool, Ordering::SeqCst},
};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use embassy_time::{Duration, with_timeout};
use pm_board::{DEBUG_MEMORY, DISP_FRAMEBUFFER, HOR_RES, SHOW_FPS, VER_RES};
use pm_control::{input_router::input_router_poll_stick, remoteinputs::remote_data};
use pm_drivers::{
    panel::{LcdPanel, PANEL},
    touch::TOUCH,
};
use pm_hal::{
    Pool, heap,
    sync::Critical,
    task,
    time::{delay_ticks, now_ms},
};
use pm_services::sleep_timer::reset_sleep_timer;
use pm_settings::{
    state::settings_get_device,
    types::{HbmMode, ScreenRotation},
};
use pm_ui::{
    AppWindow, DisplayTouchPoint, Screen, Theme, UiState,
    slint::{
        ComponentHandle, Model, ModelRc, Rgb8Pixel, Timer, TimerMode, VecModel,
        platform::software_renderer::RenderingRotation,
    },
};

const TAG: &CStr = c"PUBMOTE-SLINT-DISPLAY";
/// Height of a full-width chunk. Three short buffers instead of two: this is internal DMA RAM, and
/// there is little of it. The height must be even, or every other chunk would start on an odd row,
/// which these panels show as seams.
pub const CHUNK_LINES: usize = (VER_RES as usize / 30) & !1;

static FIRST_FRAME_COMPLETE: Signal<CriticalSectionRawMutex, ()> = Signal::new();
/// Hands the panel from the task that starts it to the UI task.
static PANEL_READY: Signal<CriticalSectionRawMutex, LcdPanel> = Signal::new();
const START_TIMEOUT: Duration = Duration::from_secs(5);
static PREPARED: AtomicBool = AtomicBool::new(false);
/// Waits here from [`display_prepare`] until the UI task takes them.
static BUFFERS: Critical<Option<Buffers>> = Critical::new(None);

fn mem_mark(label: &str) {
    if DEBUG_MEMORY {
        pm_hal::logw!(
            c"PUBMOTE-MEM",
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
/// Any task: turns the picture and the touch positions of a running UI at once.
pub fn display_set_rotation(rotation: ScreenRotation) {
    if panel_is_initialized() {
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
    panel::display_set_hbm(preferences.hbm_mode == HbmMode::Always);
    pm_hal::logi!(c"PUBMOTE-BOOT", "First frame visible");
    if let Some(window) = get_slint_window() {
        window.global::<UiState>().set_splash_visible(true);
    }
    FIRST_FRAME_COMPLETE.signal(());
}
fn page_slide_state() -> PageSlideState {
    let Some(window) = get_slint_window() else {
        return PageSlideState { current: -1, outgoing: -1, ..Default::default() };
    };
    let bg = window.global::<Theme>().get_bg();
    PageSlideState {
        available: window.get_native_slide_available(),
        active: window.get_native_slide_active(),
        moving: window.get_native_pages_move(),
        current: window.get_native_slide_incoming() as i32,
        outgoing: window.get_native_slide_outgoing() as i32,
        incoming_x: window.get_native_slide_incoming_x(),
        outgoing_x: window.get_native_slide_outgoing_x(),
        menu_y: window.get_native_slide_menu_y(),
        menu_closes: window.get_native_slide_incoming() == Screen::Stats,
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
fn menu_look(screen: i32) -> Option<MenuLook> {
    let window = get_slint_window().filter(|_| screen == Screen::Menu as i32)?;
    let state = window.global::<UiState>();
    Some(MenuLook {
        connect: state.get_menu_show_connect().then(|| state.get_menu_connect_label()),
        pocket_mode: state.get_pocket_mode_active(),
        scroll: state.get_scroll_offset_y(),
        accent: window.global::<Theme>().get_accent(),
    })
}
/// The callbacks and the rotation of the real UI.
pub fn loop_config() -> LoopConfig {
    LoopConfig {
        rotation: rendering_rotation(settings_get_device().screen_rotation),
        rotated: |rotation| {
            if let Some(window) = get_slint_window() {
                apply_panel_geometry(&window, rotation);
            }
        },
        touch_release: reset_sleep_timer,
        touch_points: display_test_touch_points,
        first_frame: display_first_frame,
        pages: PageSource { state: page_slide_state, capture: capture_page, look: menu_look },
    }
}

fn create_window() -> Rc<UiWindowAdapter> {
    let window = AppWindow::new().unwrap();
    apply_panel_geometry(&window, RenderingRotation::NoRotation);
    window.set_page_cache_enabled(true);
    set_slint_window(Some(window));
    event_loop::take_adapter().unwrap()
}
/// Starts the panel and then reads the touch controller for ever. On `System`, from [`display_prepare`] on.
/// Needs the I2C bus.
pub async fn panel_task() {
    let panel = LcdPanel::start(&PANEL).await;
    let panel = panel.unwrap_or_else(|e| panic!("ESP_ERROR_CHECK failed: {e:?} in panel_init"));
    panel::set_initialized();
    PANEL_READY.signal(panel);
    if let Some(config) = &TOUCH {
        run_touch(config).await;
    }
}
/// The Slint event loop. On `Ui`, from [`display_init`] on. Not `Send`.
pub async fn ui_task() {
    pm_hal::logi!(TAG, "Slint task started");
    let buffers = BUFFERS.with(|b| b.take()).expect("display_prepare was not called");
    match &buffers {
        // Ordinary frames and cached page rows share the internal SRAM DMA chunks.
        Buffers::Lines(_) => pm_hal::logi!(TAG, "Using internal SRAM chunked rendering mode"),
        Buffers::Frames(_) => pm_hal::logi!(TAG, "Using PSRAM framebuffer rendering mode"),
    }
    pm_hal::logi!(TAG, "Initializing Slint ESP platform...");
    event_loop::platform_init();

    pm_hal::logi!(TAG, "Creating AppWindow...");
    mem_mark("pre AppWindow");
    let adapter = create_window();
    mem_mark("post AppWindow");
    // The callbacks may already set the brightness.
    let panel = with_timeout(START_TIMEOUT, PANEL_READY.wait()).await.expect("the panel did not start within 5 s");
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
    UiLoop::new(adapter, panel, buffers, loop_config()).run().await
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
/// Moves the focus with the stick, and decides whether the stick controls the board.
/// On `Control`, from [`display_init`] on.
pub async fn stick_navigation_task() {
    let mut overlay = FpsOverlay::default();
    loop {
        if ui_window_exists() {
            let input = remote_data();
            input_router_poll_stick(input.js_x, input.js_y);
            if SHOW_FPS {
                overlay.poll();
            }
        }
        delay_ticks(30).await;
    }
}

/// Begins panel setup without starting UI tasks; [`display_init`] joins it.
pub fn display_prepare() {
    if PREPARED.swap(true, SeqCst) {
        return;
    }
    pm_hal::logi!(TAG, "Initializing Slint display wrapper");
    // Before the stack of the Slint task, which would split the free memory.
    let buffers = if DISP_FRAMEBUFFER { framebuffers() } else { chunk_buffers() };
    BUFFERS.with(|b| *b = Some(buffers));
}
fn framebuffers() -> Buffers {
    let (width, height) = (HOR_RES as usize, VER_RES as usize);
    pm_hal::logi!(TAG, "Framebuffers: {} bytes of PSRAM", FrameBuffers::bytes(width, height));
    Buffers::Frames(FrameBuffers::new(width, height).expect("no memory for the framebuffers"))
}
fn chunk_buffers() -> Buffers {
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
    match ChunkBuffers::new(HOR_RES as usize, CHUNK_LINES) {
        Ok(buffers) => Buffers::Lines(buffers),
        Err(i) => {
            pm_hal::loge!(TAG, "Failed to allocate chunk buffer {}!", i);
            panic!("no memory for the chunk buffers");
        }
    }
}
/// Waits for the first frame. Call it once [`ui_task`] runs. The first frame and the Wi-Fi start both need much internal
/// heap, so they must come one after the other.
pub async fn display_init() {
    with_timeout(START_TIMEOUT, FIRST_FRAME_COMPLETE.wait()).await.expect("no frame within 5 s");
}
#[cfg(not(target_os = "none"))]
pub mod fake {
    use super::*;
    use crate::ui::slint_window::{set_platform_ready, set_ui_task};
    /// Ends all tasks and undoes [`display_prepare`] and [`display_init`].
    pub fn reset() {
        pm_hal::fake::exec::reset();
        set_slint_window(None);
        set_ui_task(None);
        set_platform_ready(false);
        PREPARED.store(false, SeqCst);
        BUFFERS.with(|b| b.take());
        PANEL_READY.reset();
        FIRST_FRAME_COMPLETE.reset();
        panel::fake::reset();
    }
}
