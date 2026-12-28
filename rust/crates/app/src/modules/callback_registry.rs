use alloc::vec::Vec;
use core::ffi::CStr;
use pm_hal::{loge, logw};

const TAG: &CStr = c"PUBREMOTE-CALLBACK_REGISTRY";
pub type Callback = fn();
/// An ordered list of callbacks. The same one can be in it twice.
#[derive(Default)]
pub struct CallbackRegistry(pub Vec<Callback>);
impl CallbackRegistry {
    pub const fn new() -> Self {
        CallbackRegistry(Vec::new())
    }
    pub fn register_cb(&mut self, cb: Callback) {
        if self.0.try_reserve(1).is_err() {
            loge!(TAG, "Failed to allocate memory for callback registry");
            return;
        }
        self.0.push(cb);
    }
    /// Removes the first match.
    pub fn remove_cb(&mut self, cb: Callback) {
        match self.0.iter().position(|c| core::ptr::fn_addr_eq(*c, cb)) {
            Some(index) => {
                self.0.remove(index);
            }
            None => logw!(TAG, "Callback not found in registry"),
        }
    }
    /// Calls all in order. `cleanup` empties the list afterwards.
    pub fn registry_cb(&mut self, cleanup: bool) {
        for cb in &self.0 {
            cb();
        }
        if cleanup {
            self.0 = Vec::new();
        }
    }
}
