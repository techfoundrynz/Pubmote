//! The temperature sensor in the chip. The PHY library uses it too and sets its range, so [`read`] only looks which
//! range is set.
use super::adc;
use esp_hal::peripherals::SENS;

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
/// Whole °C. `None` if the sensor was off, or does not answer. Then the next call may work.
pub(super) fn read() -> Option<i8> {
    let control = SENS::regs().sar_tsens_ctrl();
    if control.read().sar_tsens_power_up().bit_is_clear() {
        turn_on();
        return None;
    }
    control.modify(|_, w| w.sar_tsens_dump_out().set_bit());
    let ready = (0..1000).any(|_| control.read().sar_tsens_ready().bit_is_set());
    control.modify(|_, w| w.sar_tsens_dump_out().clear_bit());
    let raw = control.read().sar_tsens_out().bits() as i32;
    let offset = match adc::sensor_range() {
        5 => -2,
        7 => -1,
        15 => 0,
        11 => 1,
        10 => 2,
        _ => return None,
    };
    let celsius = (4386 * raw - 278_800 * offset - 205_200) / 10_000;
    ready.then(|| celsius.clamp(-128, 127) as i8)
}
