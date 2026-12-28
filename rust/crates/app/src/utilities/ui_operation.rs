//! UI-task entry points. `work` runs on a worker and must not touch Slint;
//! `completed` runs on the UI task once the overlay is gone.
use alloc::boxed::Box;
use pm_hal::EspResult;
pub type Work = Box<dyn FnOnce() -> EspResult + Send>;
pub type Completed = Option<Box<dyn FnOnce() + Send>>;
pub fn ui_operation_start(_message: &str, _work: Work, _completed: Completed) -> bool { todo!() }
pub fn ui_processing_begin(_message: &str) -> bool { todo!() }
/// Keeps the overlay visible for at least 500 ms.
pub fn ui_processing_end(_completed: Completed) { todo!() }
pub fn ui_processing_active() -> bool { todo!() }
/// Debounced save without the overlay; only a failure is shown.
pub fn ui_save_quietly(_work: fn() -> EspResult) { todo!() }
pub fn ui_save_quietly_flush() { todo!() }
pub fn ui_restart() { todo!() }
