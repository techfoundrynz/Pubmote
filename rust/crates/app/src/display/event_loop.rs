use alloc::boxed::Box;
/// Runs `event` on the UI task (`slint::invoke_from_event_loop`). Safe from any
/// task. Events run in order. Dropped if the UI has not started yet.
pub fn invoke_from_event_loop(_event: impl FnOnce() + Send + 'static) { todo!() }
/// Same, for an already boxed event.
pub fn post(event: Box<dyn FnOnce() + Send>) { invoke_from_event_loop(event) }
