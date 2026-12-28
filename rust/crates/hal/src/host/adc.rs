use crate::{AdcUnit, EspErr, EspResult};
use alloc::{boxed::Box, collections::BTreeMap, vec::Vec};
use std::sync::Mutex;

/// Gets the GPIO.
pub type Reader = Box<dyn FnMut(i32) -> EspResult<i32> + Send>;
static READER: Mutex<Option<Reader>> = Mutex::new(None);
static CONFIGURED: Mutex<Vec<i32>> = Mutex::new(Vec::new());
static RAW: Mutex<BTreeMap<i32, i32>> = Mutex::new(BTreeMap::new());

/// Creates both one-shot units and their calibration (12 bit, 12 dB).
pub fn init() -> EspResult {
    Ok(())
}
/// The ADC unit and channel of a GPIO, if it has one.
pub fn channel_of(pin: i32) -> Option<(AdcUnit, i32)> {
    match pin {
        1..=10 => Some((AdcUnit::One, pin - 1)),
        11..=20 => Some((AdcUnit::Two, pin - 11)),
        _ => None,
    }
}
/// The GPIO of a channel (`adc_oneshot_channel_to_io`).
pub fn pin_of(unit: AdcUnit, channel: i32) -> i32 {
    channel + if unit == AdcUnit::One { 1 } else { 11 }
}
pub fn config_channel(unit: AdcUnit, channel: i32) -> EspResult {
    CONFIGURED.lock().unwrap().push(pin_of(unit, channel));
    Ok(())
}
pub fn read(unit: AdcUnit, channel: i32) -> EspResult<i32> {
    if let Some(reader) = &mut *READER.lock().unwrap() {
        return reader(pin_of(unit, channel));
    }
    RAW.lock().unwrap().get(&pin_of(unit, channel)).copied().ok_or(EspErr::TIMEOUT)
}
/// Millivolts from a raw reading, or an error when the eFuse has no calibration.
pub fn raw_to_mv(_unit: AdcUnit, raw: i32) -> EspResult<i32> {
    Ok(raw * 3100 / 4095)
}
pub mod fake {
    use super::*;
    pub fn reset() {
        RAW.lock().unwrap().clear();
        *READER.lock().unwrap() = None;
        CONFIGURED.lock().unwrap().clear();
    }
    /// The GPIOs that were configured since the last call.
    pub fn take_configured() -> Vec<i32> {
        core::mem::take(&mut *CONFIGURED.lock().unwrap())
    }
    /// Asks `reader` for every reading from now on, instead of the values of [`set`].
    pub fn read_with(reader: Reader) {
        *READER.lock().unwrap() = Some(reader);
    }
    /// Sets the raw reading of a GPIO. Unset pins return `TIMEOUT`.
    pub fn set(pin: i32, raw: i32) {
        RAW.lock().unwrap().insert(pin, raw);
    }
}
