//! Battery voltage from a resistor divider on an ADC1 channel. No charger data.
use crate::charge::charge_driver::RemotePowerState;
use pm_board as board;
use pm_hal::{AdcUnit, EspErr, EspResult, adc, time};

const TAG: &core::ffi::CStr = c"PUBREMOTE-CHARGE_DRIVER_ADC";
const NUM_SAMPLES: usize = 3;
/// The channel number on ADC1, not a GPIO.
const CHANNEL: i32 = match board::BAT_ADC {
    Some(channel) => channel,
    None => -1,
};

pub fn adc_charge_driver_init() -> EspResult {
    if CHANNEL < 0 {
        return Err(EspErr::INVALID_ARG);
    }
    adc::config_channel(AdcUnit::One, CHANNEL)
}

async fn adc_get_battery_voltage(channel: i32, factor: i32) -> u16 {
    let (mut samples, mut sum) = (0, 0);
    for _ in 0..NUM_SAMPLES {
        let Ok(raw) = adc::read(AdcUnit::One, channel) else {
            pm_hal::loge!(TAG, "Failed to read battery voltage.");
            continue;
        };
        let Ok(mv) = adc::raw_to_mv(AdcUnit::One, raw) else {
            pm_hal::loge!(TAG, "Failed to convert raw value to voltage.");
            continue;
        };
        sum += mv;
        samples += 1;
        time::delay_ticks(1).await;
    }
    if samples == 0 {
        pm_hal::loge!(TAG, "Failed to read battery voltage.");
        return 0;
    }
    (sum / samples * factor) as u16
}

pub async fn adc_get_power_state() -> RemotePowerState {
    adc_get_power_state_of(CHANNEL, board::BAT_ADC_F as i32).await
}
/// Public for the tests, which run for a board without this driver.
pub async fn adc_get_power_state_of(channel: i32, factor: i32) -> RemotePowerState {
    RemotePowerState { voltage: adc_get_battery_voltage(channel, factor).await, ..RemotePowerState::EMPTY }
}
