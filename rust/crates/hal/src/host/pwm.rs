use crate::{
    EspErr, EspResult,
    ledc_clock::{ClockUse, auto_divisor},
};
use alloc::vec::Vec;
use std::sync::Mutex;

/// One recorded call.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Op {
    Timer { timer: u8, freq_hz: u32, bits: u8 },
    Channel { channel: u8, timer: u8, pin: i32, duty: u32, invert: bool },
    Duty { channel: u8, duty: u32 },
}
struct State {
    clocks: ClockUse,
    ops: Vec<Op>,
}
static STATE: Mutex<State> = Mutex::new(State { clocks: ClockUse::new(), ops: Vec::new() });

fn record(op: Op) {
    STATE.lock().unwrap().ops.push(op);
}
/// `ledc_timer_config` with `LEDC_AUTO_CLK`: sets the frequency and restarts the timer.
pub fn timer_config(timer: u8, freq_hz: u32, bits: u8) -> EspResult {
    record(Op::Timer { timer, freq_hz, bits });
    if freq_hz == 0 || bits == 0 {
        return Err(EspErr::INVALID_ARG);
    }
    let (clock, _) = auto_divisor(freq_hz, bits).ok_or(EspErr::FAIL)?;
    STATE.lock().unwrap().clocks.claim(timer, clock)
}
/// `ledc_channel_config`: connects a channel to a timer and a pin.
pub fn channel_config(channel: u8, timer: u8, pin: i32, duty: u32, invert: bool) -> EspResult {
    record(Op::Channel { channel, timer, pin, duty, invert });
    if super::gpio::is_valid(pin) { Ok(()) } else { Err(EspErr::INVALID_ARG) }
}
/// `ledc_set_duty` and `ledc_update_duty`.
pub fn set_duty(channel: u8, duty: u32) -> EspResult {
    record(Op::Duty { channel, duty });
    Ok(())
}
pub mod fake {
    pub use super::Op;
    use super::*;
    pub fn reset() {
        *STATE.lock().unwrap() = State { clocks: ClockUse::new(), ops: Vec::new() };
    }
    /// Every call since the last reset.
    pub fn ops() -> Vec<Op> {
        STATE.lock().unwrap().ops.clone()
    }
    /// The last duty of a channel.
    pub fn duty(channel: u8) -> Option<u32> {
        ops().into_iter().rev().find_map(|op| match op {
            Op::Duty { channel: c, duty } | Op::Channel { channel: c, duty, .. } if c == channel => Some(duty),
            _ => None,
        })
    }
}
