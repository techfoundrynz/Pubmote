//! HCI transport for tests of `ble_host`: the test plays the controller.
use crate::{EspResult, ble_host::Port, sync::Queue};
use alloc::vec::Vec;
use std::sync::{LazyLock, Mutex};

pub struct FakePort;
pub static PORT: FakePort = FakePort;

/// Packets to the host. An empty one only wakes it up.
static TO_HOST: LazyLock<Queue<Vec<u8>>> = LazyLock::new(|| Queue::new(1000).unwrap());
static STATE: Mutex<fake::State> = Mutex::new(fake::State { open: false, on_send: None });

impl Port for FakePort {
    fn open(&self) -> EspResult {
        STATE.lock().unwrap().open = true;
        Ok(())
    }
    fn close(&self) -> EspResult {
        STATE.lock().unwrap().open = false;
        Ok(())
    }
    fn send(&self, packet: &[u8]) {
        let on_send = STATE.lock().unwrap().on_send;
        if let Some(on_send) = on_send {
            on_send(packet);
        }
    }
    fn recv(&self, buf: &mut [u8], timeout_ms: u32) -> usize {
        let Some(packet) = TO_HOST.receive(timeout_ms) else { return 0 };
        buf[..packet.len()].copy_from_slice(&packet);
        packet.len()
    }
    fn wake(&self) {
        let _ = TO_HOST.send(Vec::new(), 0);
    }
}
pub mod fake {
    use super::*;
    pub(super) struct State {
        pub open: bool,
        pub on_send: Option<fn(&[u8])>,
    }
    pub fn reset() {
        *STATE.lock().unwrap() = State { open: false, on_send: None };
        TO_HOST.clear();
    }
    pub fn is_open() -> bool {
        STATE.lock().unwrap().open
    }
    /// Gets every packet from the host, with the type byte in front.
    pub fn on_send(f: fn(&[u8])) {
        STATE.lock().unwrap().on_send = Some(f);
    }
    /// Sends a packet to the host.
    pub fn push(packet: &[u8]) {
        let _ = TO_HOST.send(packet.to_vec(), 0);
    }
}
