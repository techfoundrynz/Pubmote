//! The console port, kept in memory. Output is recorded before the `\n` to
//! `\r\n` conversion of the device.
use crate::{ConsolePort, EspErr, EspResult};
use alloc::collections::VecDeque;
use core::fmt::{self, Write};
use std::{
    sync::{Condvar, Mutex, MutexGuard},
    vec::Vec,
};

struct State {
    port: ConsolePort,
    connected: bool,
    installed: bool,
    cancelled: bool,
    install_error: Option<EspErr>,
    installs: u32,
    key_delay_ms: u32,
    ended: bool,
    input: VecDeque<u8>,
    output: Vec<u8>,
}
const START: State = State {
    port: ConsolePort::UsbSerialJtag,
    connected: false,
    installed: false,
    cancelled: false,
    install_error: None,
    installs: 0,
    key_delay_ms: 0,
    ended: false,
    input: VecDeque::new(),
    output: Vec::new(),
};
static STATE: Mutex<State> = Mutex::new(START);
static CHANGED: Condvar = Condvar::new();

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
/// True while a USB host sends frames. Always false for a UART.
pub fn usb_connected() -> bool {
    let state = state();
    state.port == ConsolePort::UsbSerialJtag && state.connected
}
/// Takes the port into interrupt mode, with input. Without it only output works.
pub fn install() -> EspResult {
    let mut state = state();
    if state.installed {
        return Err(EspErr::INVALID_STATE);
    }
    if let Some(error) = state.install_error {
        return Err(error);
    }
    state.installed = true;
    state.cancelled = false;
    state.installs += 1;
    Ok(())
}
/// The task that reads must have ended.
pub fn uninstall() {
    state().installed = false;
}
pub fn is_installed() -> bool {
    state().installed
}
/// Waits for one byte, `\r` read as `\n`. `None` after [`cancel_read`].
pub fn read() -> Option<u8> {
    let mut state = state();
    loop {
        if state.cancelled || !state.installed {
            return None;
        }
        if let Some(byte) = take(&mut state) {
            let delay = state.key_delay_ms;
            drop(state);
            super::time::fake::advance_ms(delay as u64);
            return Some(byte);
        }
        if state.ended {
            return None;
        }
        state = CHANGED.wait(state).unwrap_or_else(|e| e.into_inner());
    }
}
/// Without waiting; `None` also without [`install`].
pub fn try_read() -> Option<u8> {
    let mut state = state();
    if state.installed { take(&mut state) } else { None }
}
fn take(state: &mut State) -> Option<u8> {
    let byte = state.input.pop_front()?;
    CHANGED.notify_all();
    Some(if byte == b'\r' { b'\n' } else { byte })
}
/// Ends the current and all later [`read`] calls until the next [`install`].
pub fn cancel_read() {
    state().cancelled = true;
    CHANGED.notify_all();
}
/// Writes the whole text without other output in between.
pub fn write(text: &[u8]) {
    state().output.extend_from_slice(text);
}
/// For interrupts and panics: takes no lock and waits for the hardware.
pub fn write_polling(text: &[u8]) {
    write(text);
}
/// Like [`write()`]. Formatting an argument must not write or log.
pub fn print(args: fmt::Arguments) {
    struct Out(MutexGuard<'static, State>);
    impl Write for Out {
        fn write_str(&mut self, text: &str) -> fmt::Result {
            self.0.output.extend_from_slice(text.as_bytes());
            Ok(())
        }
    }
    let _ = Out(state()).write_fmt(args);
}
/// Waits until the host has taken the output, for a limited time.
pub fn flush() {}

pub mod fake {
    use super::*;
    pub fn reset() {
        *state() = START;
        CHANGED.notify_all();
    }
    pub fn set_connected(connected: bool) {
        state().connected = connected;
    }
    pub fn set_install_error(error: Option<EspErr>) {
        state().install_error = error;
    }
    pub fn installs() -> u32 {
        state().installs
    }
    /// Queues input, as if the user typed it.
    pub fn send(text: &str) {
        send_bytes(text.as_bytes());
    }
    pub fn send_bytes(bytes: &[u8]) {
        state().input.extend(bytes);
        CHANGED.notify_all();
    }
    pub fn input_left() -> usize {
        state().input.len()
    }
    /// Reads return `None` once all input is used.
    pub fn end_input() {
        state().ended = true;
        CHANGED.notify_all();
    }
    /// Every [`read`] of a byte moves the manual clock by this much.
    pub fn set_key_delay(ms: u32) {
        state().key_delay_ms = ms;
    }
    /// All output since the last call.
    pub fn take_output() -> Vec<u8> {
        core::mem::take(&mut state().output)
    }
}
