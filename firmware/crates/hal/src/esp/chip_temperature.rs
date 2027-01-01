//! The temperature sensor in the chip. The PHY library corrects the radio with it and sets its range, so the functions
//! here only look which range is set.
use super::adc;
use esp_hal::{efuse, peripherals::SENS};

/// ESP-IDF's value for -10 to 80 °C.
const RANGE: u8 = 15;

/// Turns the sensor on. Only before a radio starts.
pub(super) fn start() {
    adc::power_analog();
    adc::set_sensor_range(RANGE);
    turn_on();
    esp_hal::delay::Delay::new().delay_millis(3);
}
fn turn_on() {
    let sens = SENS::regs();
    sens.sar_peri_clk_gate_conf().modify(|_, w| w.tsens_clk_en().set_bit());
    // SAFETY: the values of ESP-IDF.
    sens.sar_tsens_ctrl2().modify(|_, w| unsafe { w.sar_tsens_xpd_force().bits(1) });
    sens.sar_tsens_ctrl().modify(|_, w| w.sar_tsens_power_up_force().set_bit().sar_tsens_power_up().set_bit());
}
/// Measures the temperature in °C. `None` if the sensor was off, or does not answer. Then the next call may work.
pub(super) fn measure() -> Option<i8> {
    let control = SENS::regs().sar_tsens_ctrl();
    if control.read().sar_tsens_power_up().bit_is_clear() {
        turn_on();
        return None;
    }
    control.modify(|_, w| w.sar_tsens_dump_out().set_bit());
    let ready = (0..1000).any(|_| control.read().sar_tsens_ready().bit_is_set());
    control.modify(|_, w| w.sar_tsens_dump_out().clear_bit());
    ready.then(last)?
}
/// The last measurement in °C, by [`measure`] or by the PHY library. Leaves the sensor alone.
pub(super) fn last() -> Option<i8> {
    let raw = SENS::regs().sar_tsens_ctrl().read().sar_tsens_out().bits();
    // As `esp_hal::tsens`, which would turn the sensor off afterwards.
    let offset = match adc::sensor_range() {
        5 => -2.0,
        7 => -1.0,
        15 => 0.0,
        11 => 1.0,
        10 => 2.0,
        _ => return None,
    };
    let correction = f32::from(efuse::temperature_sensor_calibration().unwrap_or(0)) / 10.0;
    (raw != 0).then(|| (f32::from(raw) * 0.4386 - offset * 27.88 - 20.52 - correction) as i8)
}
