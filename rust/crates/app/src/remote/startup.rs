//! Callbacks that run once, when boot is confirmed.
use crate::modules::callback_registry::{Callback, CallbackRegistry};
use pm_hal::sync::Mutex;

static STARTUP: Mutex<CallbackRegistry> = Mutex::new(CallbackRegistry::new());

pub fn register_startup_cb(callback: Callback) {
    STARTUP.lock().register_cb(callback);
}
pub fn remove_startup_cb(callback: Callback) {
    STARTUP.lock().remove_cb(callback);
}
pub fn startup_cb() {
    // Taken out, so a callback may use the registry.
    let mut callbacks = core::mem::take(&mut *STARTUP.lock());
    callbacks.registry_cb(true);
}
