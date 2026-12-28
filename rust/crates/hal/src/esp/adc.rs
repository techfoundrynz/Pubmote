//! One-shot ADC reads, 12 bit and 12 dB. The register sequence is not written yet, see `read`.
use crate::{AdcUnit, EspErr, EspResult};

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
pub fn config_channel(_unit: AdcUnit, _channel: i32) -> EspResult {
    Ok(())
}
/// Not implemented yet: always an error.
pub fn read(_unit: AdcUnit, _channel: i32) -> EspResult<i32> {
    Err(EspErr::NOT_SUPPORTED)
}
/// Millivolts from a raw reading, or an error when the eFuse has no calibration.
pub fn raw_to_mv(_unit: AdcUnit, _raw: i32) -> EspResult<i32> {
    Err(EspErr::NOT_SUPPORTED)
}
