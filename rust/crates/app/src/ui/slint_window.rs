use pm_ui::AppWindow;
/// UI task only; other tasks must go through `invoke_from_event_loop`. Returns
/// `None` before the window exists and on any other task.
pub fn get_slint_window() -> Option<AppWindow> { todo!() }
/// True only after the Slint platform is initialized.
pub fn ui_display_ready() -> bool { todo!() }
