//! The console port, kept in memory. Output is recorded before the `\n` to
//! `\r\n` conversion of the device.
use crate::ConsolePort;
use alloc::{collections::VecDeque, vec::Vec};
use core::{
    future::poll_fn,
    task::{Poll, Waker},
};
use embassy_sync::{
    blocking_mutex::raw::CriticalSectionRawMutex,
    mutex::{Mutex as AsyncMutex, MutexGuard as AsyncGuard},
};
use std::sync::{Mutex, MutexGuard};

struct State {
    port: ConsolePort,
    connected: bool,
    key_delay_ms: u32,
    input: VecDeque<u8>,
    output: Vec<u8>,
    reader: Option<Waker>,
}
const START: State = State {
    port: ConsolePort::UsbSerialJtag,
    connected: false,
    key_delay_ms: 0,
    input: VecDeque::new(),
    output: Vec::new(),
    reader: None,
};
static STATE: Mutex<State> = Mutex::new(START);
static WRITER: AsyncMutex<CriticalSectionRawMutex, ()> = AsyncMutex::new(());

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Call once at boot, before the first output.
pub fn set_port(port: ConsolePort) {
    state().port = port;
}
pub fn port() -> ConsolePort {
    state().port
}
/// True while a USB host sends frames, so not on a charger or power bank. Always
/// false for a UART. Takes a few milliseconds on the device.
pub async fn usb_connected() -> bool {
    let state = state();
    state.port == ConsolePort::UsbSerialJtag && state.connected
}
/// Waits for one byte, `\r` read as `\n`. Losing a race in `select` loses no input.
pub async fn read() -> u8 {
    let (byte, delay) = poll_fn(|cx| {
        let mut state = state();
        match state.input.pop_front() {
            Some(byte) => Poll::Ready((byte, state.key_delay_ms)),
            None => {
                state.reader = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    })
    .await;
    if delay > 0 {
        super::time::fake::advance_ms(delay as u64);
    }
    if byte == b'\r' { b'\n' } else { byte }
}
/// Run this beside the reader. Only the UART of the device needs it.
pub async fn receive() {
    core::future::pending().await
}
/// The right to write. Nothing else writes while it lives.
pub struct Out(#[allow(dead_code)] AsyncGuard<'static, CriticalSectionRawMutex, ()>);

pub async fn lock() -> Out {
    Out(WRITER.lock().await)
}
/// Writes the whole text without other output in between.
pub async fn write(text: &[u8]) {
    lock().await.write(text).await;
}
impl Out {
    /// Waits until the host has taken all of the text.
    pub async fn write(&mut self, text: &[u8]) {
        write_polling(text);
    }
}
/// For interrupts, early boot and panics: takes no lock and waits for the hardware.
pub fn write_polling(text: &[u8]) {
    state().output.extend_from_slice(text);
}

pub mod fake {
    use super::*;
    pub fn reset() {
        *state() = START;
    }
    pub fn set_connected(connected: bool) {
        state().connected = connected;
    }
    /// Queues input, as if the user typed it.
    pub fn send(text: &str) {
        send_bytes(text.as_bytes());
    }
    pub fn send_bytes(bytes: &[u8]) {
        let mut state = state();
        state.input.extend(bytes);
        if let Some(reader) = state.reader.take() {
            reader.wake();
        }
    }
    pub fn input_left() -> usize {
        state().input.len()
    }
    /// Reading a byte moves the manual clock by this much.
    pub fn set_key_delay(ms: u32) {
        state().key_delay_ms = ms;
    }
    /// All output since the last call.
    pub fn take_output() -> Vec<u8> {
        core::mem::take(&mut state().output)
    }
}
