//! Bluetooth controller for tests: the test plays it, packet by packet.
use crate::{EspErr, EspResult, ble::TransportError};
use alloc::vec::Vec;
use bt_hci_transport::{PacketKind, PacketToController, PacketToHost, Transport, WithIndicator};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel};
use embedded_io::ErrorType;
use std::sync::Mutex;

pub struct Port(());
static TO_HOST: Channel<CriticalSectionRawMutex, Vec<u8>, 1000> = Channel::new();

pub fn open() -> EspResult<Port> {
    let mut state = fake::state();
    state.opened += 1;
    if state.open {
        return Err(EspErr::INVALID_STATE);
    }
    if state.failures > 0 {
        state.failures -= 1;
        return Err(EspErr::NO_MEM);
    }
    state.open = true;
    TO_HOST.clear();
    Ok(Port(()))
}
impl Drop for Port {
    fn drop(&mut self) {
        fake::state().open = false;
    }
}
impl ErrorType for Port {
    type Error = TransportError;
}
impl Transport for Port {
    async fn read<'a, P: PacketToHost<'a>>(&self, rx: &'a mut [u8]) -> Result<P, TransportError> {
        let packet = TO_HOST.receive().await;
        let mut reader = &packet[..];
        let kind = PacketKind::read(&mut reader)?;
        Ok(P::read_hci(kind, &mut reader, rx)?)
    }
    async fn write<P: PacketToController>(&self, tx: &P) -> Result<(), TransportError> {
        let mut packet = Vec::new();
        WithIndicator::new(tx).write_hci(&mut packet).map_err(|_| TransportError)?;
        let on_send = fake::state().on_send;
        if let Some(on_send) = on_send {
            on_send(&packet);
        }
        Ok(())
    }
}
pub mod fake {
    use super::*;
    /// The port without the filter of [`crate::ble`].
    pub use super::{Port, open};
    use std::sync::MutexGuard;
    pub struct State {
        pub open: bool,
        /// How often `open` was called.
        pub opened: u32,
        /// So many calls of `open` fail.
        pub failures: u32,
        /// Gets every packet from the host, with the kind in front.
        pub on_send: Option<fn(&[u8])>,
    }
    const NEW: State = State { open: false, opened: 0, failures: 0, on_send: None };
    static STATE: Mutex<State> = Mutex::new(NEW);

    pub fn state() -> MutexGuard<'static, State> {
        STATE.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn reset() {
        *state() = NEW;
        TO_HOST.clear();
    }
    /// Sends a packet to the host, with the kind in front.
    pub fn push(packet: &[u8]) {
        TO_HOST.try_send(packet.to_vec()).expect("the host does not read");
    }
}
