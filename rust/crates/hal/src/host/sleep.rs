use crate::{EspErr, EspResult, Pull, Retained, wakeup};
use alloc::vec::Vec;
use std::sync::Mutex;

/// One recorded call, in order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Op {
    RtcPull(i32, Pull),
    RtcHoldRelease(i32),
    RtcRelease(i32),
    Ext0(i32, bool),
    /// GPIO mask, and true for "any high".
    Ext1(u64, bool),
    DeepSleep,
}
struct State {
    causes: u32,
    ext1_pins: u64,
    retained: [u32; 2],
    ops: Vec<Op>,
}
static STATE: Mutex<State> =
    Mutex::new(State { causes: wakeup::UNDEFINED, ext1_pins: 0, retained: [0; 2], ops: Vec::new() });
fn record(op: Op) {
    STATE.lock().unwrap().ops.push(op);
}

/// Bits of [`wakeup`], as `esp_sleep_get_wakeup_causes`.
pub fn wakeup_causes() -> u32 {
    STATE.lock().unwrap().causes
}
/// The GPIOs that woke the chip by EXT1, 0 for another cause.
pub fn ext1_wakeup_status() -> u64 {
    let state = STATE.lock().unwrap();
    if state.causes & wakeup::EXT1 != 0 { state.ext1_pins } else { 0 }
}
/// The pull resistors of an RTC pad, for deep sleep.
pub fn rtc_pull(pin: i32, pull: Pull) {
    record(Op::RtcPull(pin, pull));
}
/// Ends the hold of an RTC pad (`rtc_gpio_hold_dis`).
pub fn rtc_hold_release(pin: i32) {
    record(Op::RtcHoldRelease(pin));
}
/// Gives an RTC pad back to the digital GPIO matrix (`rtc_gpio_deinit`).
pub fn rtc_release(pin: i32) {
    record(Op::RtcRelease(pin));
}
/// Wakes at a level on one pad. Keeps the RTC peripherals powered.
pub fn enable_ext0(pin: i32, level: bool) -> EspResult {
    record(Op::Ext0(pin, level));
    Ok(())
}
/// Wakes when any pad of the mask is high, or any is low.
pub fn enable_ext1(pins: u64, any_high: bool) -> EspResult {
    if pins == 0 || pins >> 22 != 0 {
        return Err(EspErr::INVALID_ARG);
    }
    record(Op::Ext1(pins, any_high));
    Ok(())
}
/// Sleeps until an enabled wake source, then starts the firmware from the
/// beginning. The host fake ends the calling thread with a panic whose payload
/// is [`DeepSleep`].
pub fn deep_sleep() -> ! {
    record(Op::DeepSleep);
    std::panic::panic_any(DeepSleep)
}
/// Panic payload of [`deep_sleep`].
pub struct DeepSleep;

/// A word that survives deep sleep.
pub fn retained(word: Retained) -> u32 {
    STATE.lock().unwrap().retained[word as usize]
}
pub fn set_retained(word: Retained, value: u32) {
    STATE.lock().unwrap().retained[word as usize] = value;
}
pub mod fake {
    pub use super::Op;
    use super::*;
    pub fn reset() {
        *STATE.lock().unwrap() = State { causes: wakeup::UNDEFINED, ext1_pins: 0, retained: [0; 2], ops: Vec::new() };
    }
    /// The next boot is a wake from deep sleep by `causes`.
    pub fn set_wakeup(causes: u32, ext1_pins: u64) {
        let mut state = STATE.lock().unwrap();
        state.causes = causes;
        state.ext1_pins = ext1_pins;
    }
    /// Whether the sleep has a wake source. Without one, only a reset ends it.
    pub fn can_wake() -> bool {
        STATE.lock().unwrap().ops.iter().any(|op| matches!(op, Op::Ext0(..) | Op::Ext1(..)))
    }
    pub fn ops() -> Vec<Op> {
        STATE.lock().unwrap().ops.clone()
    }
}
