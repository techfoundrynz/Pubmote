//! The Slint platform: the event queue, the clock and the window adapter.
use crate::ui::slint_window;
use alloc::{boxed::Box, collections::VecDeque, rc::Rc};
use core::{
    cell::Cell,
    sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst},
    time::Duration,
};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use pm_hal::sync::Mutex;
use pm_ui::slint::{
    EventLoopError, PhysicalSize, PlatformError, Window,
    platform::{
        self, EventLoopProxy, Platform, Renderer, WindowAdapter,
        software_renderer::{RenderingRotation, RepaintBufferType, SoftwareRenderer},
    },
};

type Event = Box<dyn FnOnce() + Send>;
/// Without a limit: a channel that is full would drop events, and the senders cannot wait.
static QUEUE: Mutex<VecDeque<Event>> = Mutex::new(VecDeque::new());
/// There may be work for the UI loop.
static WAKE: Signal<CriticalSectionRawMutex, ()> = Signal::new();

/// Runs `event` on the UI task (`slint::invoke_from_event_loop`). Safe from any
/// task, but not from an interrupt. Events run in order. Dropped if the UI has
/// not started yet.
pub fn invoke_from_event_loop(event: impl FnOnce() + Send + 'static) {
    post(Box::new(event));
}
/// Same, for an already boxed event.
pub fn post(event: Box<dyn FnOnce() + Send>) {
    if !slint_window::ui_display_ready() {
        return;
    }
    QUEUE.lock().push_back(event);
    wake();
}
/// Starts another round of the UI loop. Any task.
pub(crate) fn wake() {
    WAKE.signal(());
}
pub(super) async fn wait_for_wake() {
    WAKE.wait().await
}
/// Runs the oldest event. Returns false if there was none.
pub(crate) fn run_one_event() -> bool {
    let event = QUEUE.lock().pop_front();
    let Some(event) = event else { return false };
    event();
    true
}

/// Lets code that uses `slint::invoke_from_event_loop` itself work as well.
struct Proxy;
impl EventLoopProxy for Proxy {
    /// The UI never ends: the remote powers off or restarts.
    fn quit_event_loop(&self) -> Result<(), EventLoopError> {
        Err(EventLoopError::NoEventLoopProvider)
    }
    fn invoke_from_event_loop(&self, event: Event) -> Result<(), EventLoopError> {
        post(event);
        Ok(())
    }
}

pub(crate) struct UiWindowAdapter {
    window: Window,
    pub renderer: SoftwareRenderer,
    pub needs_redraw: Cell<bool>,
    /// The next frame must repaint the whole panel.
    pub full_repaint_pending: Cell<bool>,
}
/// Width and height of the panel as the user sees it: a quarter turn swaps them.
pub(crate) fn rotated_size(rotation: RenderingRotation) -> (u32, u32) {
    let (width, height) = (pm_board::HOR_RES as u32, pm_board::VER_RES as u32);
    match rotation {
        RenderingRotation::Rotate90 | RenderingRotation::Rotate270 => (height, width),
        _ => (width, height),
    }
}
impl UiWindowAdapter {
    fn new() -> Rc<Self> {
        Rc::new_cyclic(|weak: &alloc::rc::Weak<Self>| UiWindowAdapter {
            window: Window::new(weak.clone()),
            // Lines are drawn into reused chunk buffers; there is no second frame
            // buffer to swap with.
            renderer: SoftwareRenderer::new_with_repaint_buffer_type(RepaintBufferType::ReusedBuffer),
            needs_redraw: Cell::new(true),
            full_repaint_pending: Cell::new(false),
        })
    }
    /// Turns the picture. A quarter turn also swaps width and height of the window.
    pub fn set_rotation(&self, rotation: RenderingRotation) {
        self.renderer.set_rendering_rotation(rotation);
        let size = self.size().to_logical(self.window.scale_factor());
        self.window.dispatch_event(platform::WindowEvent::Resized { size });
    }
    /// Grows every dirty region to the whole panel.
    pub fn set_full_alignment(&self) {
        self.renderer.set_dirty_region_alignment(pm_board::HOR_RES as u16, pm_board::VER_RES as u16);
    }
    /// The next frame repaints the whole panel, also if nothing in the UI changed.
    pub fn forget_panel(&self) {
        self.renderer.set_repaint_buffer_type(RepaintBufferType::NewBuffer);
        self.repaint_all();
    }
    /// After a full repaint: draws only changes again.
    pub fn repaint_done(&self) {
        self.renderer.set_repaint_buffer_type(RepaintBufferType::ReusedBuffer);
        self.renderer.set_dirty_region_alignment(2, 2);
        self.full_repaint_pending.set(false);
    }
    /// Repaints the whole panel with the next change.
    pub fn repaint_all(&self) {
        self.set_full_alignment();
        self.full_repaint_pending.set(true);
        self.needs_redraw.set(true);
    }
}
impl WindowAdapter for UiWindowAdapter {
    fn window(&self) -> &Window {
        &self.window
    }
    fn size(&self) -> PhysicalSize {
        let (width, height) = rotated_size(self.renderer.rendering_rotation());
        PhysicalSize::new(width, height)
    }
    fn renderer(&self) -> &dyn Renderer {
        &self.renderer
    }
    fn request_redraw(&self) {
        self.needs_redraw.set(true);
    }
}

crate::ui::ui_local::ui_local! {
    static ADAPTER: Cell<Option<Rc<UiWindowAdapter>>> = Cell::new(None);
    /// Added to the clock so that it never runs backwards when a test resets it.
    #[cfg(not(target_os = "none"))]
    static CLOCK: Cell<(u64, u64)> = Cell::new((0, 0));
}
/// How far the clock of the UI is behind, in ms.
static HELD_MS: AtomicU32 = AtomicU32::new(0);
/// Takes this time out of the clock of the UI, so that animations go on where they were.
pub(super) fn hold_clock(ms: u32) {
    HELD_MS.fetch_add(ms, SeqCst);
}
struct UiPlatform;
impl Platform for UiPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        let adapter = UiWindowAdapter::new();
        ADAPTER.with(|a| a.set(Some(adapter.clone())));
        Ok(adapter)
    }
    fn duration_since_start(&self) -> Duration {
        let now = pm_hal::time::now_ms() as u64;
        let now = now.saturating_sub(HELD_MS.load(SeqCst).into());
        #[cfg(not(target_os = "none"))]
        let now = CLOCK.with(|c| {
            let (last, mut offset) = c.get();
            if now + offset < last {
                offset = last - now;
            }
            c.set((now + offset, offset));
            now + offset
        });
        Duration::from_millis(now)
    }
    fn new_event_loop_proxy(&self) -> Option<Box<dyn EventLoopProxy>> {
        // Slint accepts one proxy per process, but tests make one platform per thread.
        static GIVEN: AtomicBool = AtomicBool::new(false);
        (!GIVEN.swap(true, SeqCst)).then(|| Box::new(Proxy) as Box<dyn EventLoopProxy>)
    }
}
/// Makes the calling task the UI task. A second call on the same thread (tests
/// with `--test-threads=1`) keeps the first platform.
pub(crate) fn platform_init() {
    slint_window::set_ui_task(Some(pm_hal::task::current()));
    let _ = platform::set_platform(Box::new(UiPlatform));
    slint_window::set_platform_ready(true);
}
/// The adapter of the window that was created last.
pub(crate) fn take_adapter() -> Option<Rc<UiWindowAdapter>> {
    ADAPTER.with(|a| a.take())
}

#[cfg(not(target_os = "none"))]
#[path = "ui_fake.rs"]
pub mod fake;
