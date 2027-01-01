//! Follows the temperature of the radio, as ESP-IDF does in `esp_phy/src/phy_common.c`: once a second, the PHY library
//! corrects the frequency and the power of the sender. `esp-radio` never does this. Without it, the radio
//! keeps the values from the temperature at which it was turned on.
use super::{chip_temperature, sync::Mutex, timer::Timer};
use crate::{EspResult, Radio};
use core::sync::atomic::{AtomicI32, Ordering::Relaxed};

const PERIOD_US: u64 = 1_000_000;

struct State {
    /// By [`Radio`].
    on: [bool; 2],
    /// Exists while a radio is on.
    timer: Option<Timer>,
}
/// Of the chip, in °C.
static TEMPERATURE: AtomicI32 = AtomicI32::new(UNKNOWN);
const UNKNOWN: i32 = i32::MIN;
static STATE: Mutex<State> = Mutex::new(State { on: [false; 2], timer: None });

unsafe extern "C" {
    // Private to the PHY library and ESP-IDF.
    fn phy_param_track_tot(wifi: bool, bluetooth: bool);
}

/// On the timer task, as in ESP-IDF.
fn track() {
    // `stop` waits for this lock, so no radio is taken down meanwhile.
    let state = STATE.lock();
    let [wifi, bluetooth] = state.on;
    if wifi || bluetooth {
        // A radio that sleeps between two packets may have turned the PHY off.
        let _on = esp_phy::enable_phy();
        // SAFETY: the PHY is on, and stays on until `_on` is dropped.
        unsafe { phy_param_track_tot(wifi, bluetooth) };
        TEMPERATURE.store(chip_temperature::last().map_or(UNKNOWN, i32::from), Relaxed);
    }
}

/// Of the chip, in °C. Only known while a radio is on.
pub(super) fn temperature() -> Option<i32> {
    Some(TEMPERATURE.load(Relaxed)).filter(|celsius| *celsius != UNKNOWN)
}
/// Call it when the radio is on. Fine to repeat.
pub(super) fn start(radio: Radio) -> EspResult {
    let mut state = STATE.lock();
    if state.timer.is_none() {
        let timer = Timer::new(c"phy-track-pll-timer", track)?;
        timer.start_now(PERIOD_US);
        state.timer = Some(timer);
    }
    state.on[radio as usize] = true;
    Ok(())
}
/// Call it before the radio goes off. Fine to repeat.
pub(super) fn stop(radio: Radio) {
    let mut state = STATE.lock();
    state.on[radio as usize] = false;
    if state.on == [false; 2] {
        state.timer = None;
        TEMPERATURE.store(UNKNOWN, Relaxed);
    }
}
