use pm_hal::ResetReason;
/// UI task only, except `ui_navigation_prepare_shutdown`.
pub fn ui_navigation_init(_reset_reason: ResetReason) { todo!() }
pub fn ui_navigation_prepare_shutdown() { todo!() }
pub fn ui_navigation_shutdown() { todo!() }
/// Reports device readiness; the splash minimum is enforced on the UI task.
pub fn ui_navigation_finish_boot() { todo!() }
/// Input workers post key events to the UI event loop.
pub fn ui_dispatch_activate() { todo!() }
pub fn ui_dispatch_activate_edge(_pressed: bool) { todo!() }
