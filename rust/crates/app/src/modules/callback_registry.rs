use alloc::vec::Vec;
pub type Callback = fn();
/// An ordered list of callbacks.
#[derive(Default)]
pub struct CallbackRegistry(pub Vec<Callback>);
impl CallbackRegistry {
    pub const fn new() -> Self { CallbackRegistry(Vec::new()) }
    pub fn register_cb(&mut self, _cb: Callback) { todo!() }
    pub fn remove_cb(&mut self, _cb: Callback) { todo!() }
    pub fn registry_cb(&mut self, _cleanup: bool) { todo!() }
}
