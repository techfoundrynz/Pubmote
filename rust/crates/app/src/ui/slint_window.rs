use super::ui_local::ui_local;
use core::{
    cell::RefCell,
    sync::atomic::{AtomicBool, Ordering::SeqCst},
};
use pm_hal::sync::Critical;
use pm_hal::task::{self, TaskHandle};
use pm_ui::{AppWindow, slint::ComponentHandle};

static UI_TASK: Critical<Option<TaskHandle>> = Critical::new(None);
static WINDOW_EXISTS: AtomicBool = AtomicBool::new(false);
static PLATFORM_READY: AtomicBool = AtomicBool::new(false);
ui_local! { static WINDOW: RefCell<Option<AppWindow>> = RefCell::new(None); }

/// UI task only; other tasks must go through `invoke_from_event_loop`. Returns
/// `None` before the window exists and on any other task.
///
/// This is a counted reference. Do not store it in a callback of the window,
/// that would keep the window alive for ever: call this function again there.
pub fn get_slint_window() -> Option<AppWindow> {
    if !on_ui_task() {
        return None;
    }
    WINDOW.with(|w| w.borrow().as_ref().map(|w| w.clone_strong()))
}
/// True only after the Slint platform is initialized.
pub fn ui_display_ready() -> bool {
    PLATFORM_READY.load(SeqCst)
}
/// Whether the window exists. For the checks that C++ makes with
/// `get_slint_window()` on tasks that may not use the window itself.
pub fn ui_window_exists() -> bool {
    WINDOW_EXISTS.load(SeqCst)
}
/// True on the task that runs the event loop.
pub fn on_ui_task() -> bool {
    let current = task::current();
    UI_TASK.with(|t| t.as_ref() == Some(&current))
}
/// The task to wake for new events.
pub(crate) fn ui_task() -> Option<TaskHandle> {
    UI_TASK.with(|t| t.clone())
}
/// Makes the calling task the UI task, or releases it.
pub(crate) fn set_ui_task(task: Option<TaskHandle>) {
    UI_TASK.with(|t| core::mem::replace(t, task));
}
pub(crate) fn set_platform_ready(ready: bool) {
    PLATFORM_READY.store(ready, SeqCst);
}
/// Only on the UI task: the window owns Slint timers, which must be destroyed there.
pub(crate) fn set_slint_window(window: Option<AppWindow>) {
    WINDOW_EXISTS.store(window.is_some(), SeqCst);
    let old = WINDOW.with(|w| w.replace(window));
    drop(old);
}
