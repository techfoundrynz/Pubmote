//! One-shot ADC reads, 12 bit and 12 dB, with the register sequence of ESP-IDF's `adc_oneshot`
//! and its curve-fitting calibration, so readings are the same.
use super::sync::Critical;
use crate::{AdcUnit, EspErr, EspResult, Mode, Pull, adc_curve};
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
use esp_hal::{
    analog::adc::Attenuation,
    efuse::{self, AdcCalibUnit},
    peripherals::{APB_SARADC, LPWR, SENS, SYSTEM},
    time::{Duration, Instant},
};

unsafe extern "C" {
    fn esp_rom_regi2c_read(block: u8, host: u8, register: u8) -> u8;
    fn rom_i2c_writeReg(block: u8, host: u8, register: u8, data: u8);
}
const SAR_BLOCK: u8 = 0x69;
const SAR_HOST: u8 = 1;
/// Switches of the analog registers' clock and access, outside the documented peripherals.
const ANA_CONFIG: *mut u32 = 0x6000_E044 as *mut u32;
const ANA_CONFIG2: *mut u32 = 0x6000_E048 as *mut u32;
const ANA_SAR_OFF: u32 = 1 << 18;
const ANA_SAR_CONFIG2: u32 = 1 << 16;

/// Both units share these registers, so one lock covers a whole conversion. It takes a few tens
/// of microseconds, with interrupts off, as in ESP-IDF.
static ADC: Critical<()> = Critical::new(());
/// Offset code of each unit, 0 until known.
static CODES: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];

fn index(unit: AdcUnit) -> usize {
    (unit == AdcUnit::Two) as usize
}
fn calibration(unit: AdcUnit) -> AdcCalibUnit {
    if unit == AdcUnit::One { AdcCalibUnit::ADC1 } else { AdcCalibUnit::ADC2 }
}

/// Creates both one-shot units and their calibration (12 bit, 12 dB).
pub fn init() -> EspResult {
    ADC.with(|()| {
        // SAFETY: the bits that ESP-IDF sets here, and `ADC` is held.
        unsafe {
            ANA_CONFIG.write_volatile(ANA_CONFIG.read_volatile() & !ANA_SAR_OFF);
            ANA_CONFIG2.write_volatile(ANA_CONFIG2.read_volatile() | ANA_SAR_CONFIG2);
            // The ADC stays powered. The Wi-Fi power detector uses the same supply.
            SENS::regs().sar_power_xpd_sar().modify(|_, w| w.force_xpd_sar().bits(3));
        }
        // Off after a power-on and after each deep sleep, but it survives all other resets. Without it no conversion
        // ever ends.
        SENS::regs().sar_peri_clk_gate_conf().modify(|_, w| w.saradc_clk_en().set_bit());
        LPWR::regs().ana_conf().modify(|_, w| w.sar_i2c_pu().set_bit());
        // The arbiter of ADC2 is in this peripheral.
        SYSTEM::regs().perip_clk_en0().modify(|_, w| w.apb_saradc_clk_en().set_bit());
        SYSTEM::regs().perip_rst_en0().modify(|_, w| w.apb_saradc_rst().set_bit());
        SYSTEM::regs().perip_rst_en0().modify(|_, w| w.apb_saradc_rst().clear_bit());
    });
    for unit in [AdcUnit::One, AdcUnit::Two] {
        let code = match efuse::rtc_calib_init_code(calibration(unit), Attenuation::_11dB) {
            Some(code) => code as u32,
            None => ADC.with(|()| self_calibrate(unit)),
        };
        CODES[index(unit)].store(code, Relaxed);
    }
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
/// The GPIO of a channel.
pub fn pin_of(unit: AdcUnit, channel: i32) -> i32 {
    channel + if unit == AdcUnit::One { 1 } else { 11 }
}
/// Makes the pin of the channel analog: input, output and pulls off.
pub fn config_channel(unit: AdcUnit, channel: i32) -> EspResult {
    if !(0..10).contains(&channel) {
        return Err(EspErr::INVALID_ARG);
    }
    super::gpio::config(pin_of(unit, channel), Mode::Disabled, Pull::None, crate::Edge::None)
}
/// `TIMEOUT` when Wi-Fi uses ADC2 at the moment.
pub fn read(unit: AdcUnit, channel: i32) -> EspResult<i32> {
    if !(0..10).contains(&channel) {
        return Err(EspErr::INVALID_ARG);
    }
    ADC.with(|()| {
        select(unit);
        attenuate(unit, channel);
        write_analog(unit, OFFSET_REFERENCE, 4);
        set_code(unit, CODES[index(unit)].load(Relaxed));
        convert(unit, 1 << channel)
    })
    .map(|raw| raw as i32)
    .ok_or(EspErr::TIMEOUT)
}
/// Millivolts from a raw reading, or an error when the eFuse has no calibration.
pub fn raw_to_mv(unit: AdcUnit, raw: i32) -> EspResult<i32> {
    let reference = efuse::rtc_calib_cal_code(calibration(unit), Attenuation::_11dB).ok_or(EspErr::NOT_SUPPORTED)?;
    Ok(adc_curve::raw_to_mv(unit, reference as u32, raw))
}

/// Register, high bit and low bit in the analog block, for ADC1. ADC2 has the same, 3 registers on.
type Field = (u8, u8, u8);
const CODE_LOW: Field = (0, 7, 0);
const CODE_HIGH: Field = (1, 3, 0);
const OFFSET_REFERENCE: Field = (2, 6, 4);
fn write_analog(unit: AdcUnit, (register, high, low): Field, value: u8) {
    let register = register + 3 * index(unit) as u8;
    write_field(register, high, low, value);
}
fn write_field(register: u8, high: u8, low: u8, value: u8) {
    let mask = ((1u16 << (high - low + 1)) - 1) as u8;
    // SAFETY: ROM functions for the SAR block, which only this module writes, with `ADC` held.
    unsafe {
        let old = esp_rom_regi2c_read(SAR_BLOCK, SAR_HOST, register);
        rom_i2c_writeReg(SAR_BLOCK, SAR_HOST, register, old & !(mask << low) | (value & mask) << low);
    }
}
/// The temperature of the chip in °C, as the PHY library last measured it. Only reads, because the library corrects the
/// radio with the same sensor.
pub(super) fn chip_temperature() -> Option<i32> {
    const SENSOR_RANGE: u8 = 6;
    let (range, raw) = ADC.with(|()| {
        // SAFETY: a ROM function that reads from the SAR block, with `ADC` held.
        let range = unsafe { esp_rom_regi2c_read(SAR_BLOCK, SAR_HOST, SENSOR_RANGE) } & 15;
        (range, SENS::regs().sar_tsens_ctrl().read().sar_tsens_out().bits())
    });
    // As `esp_hal::tsens`, which would turn the sensor off afterwards.
    let offset = match range {
        5 => -2.0,
        7 => -1.0,
        15 => 0.0,
        11 => 1.0,
        10 => 2.0,
        _ => return None,
    };
    let correction = f32::from(efuse::temperature_sensor_calibration().unwrap_or(0)) / 10.0;
    (raw != 0).then(|| (f32::from(raw) * 0.4386 - offset * 27.88 - 20.52 - correction) as i32)
}
fn set_code(unit: AdcUnit, code: u32) {
    write_analog(unit, CODE_HIGH, (code >> 8) as u8);
    write_analog(unit, CODE_LOW, code as u8);
}

/// Gives the unit to the RTC controller, started by software.
fn select(unit: AdcUnit) {
    let sens = SENS::regs();
    // SAFETY: all values are the constants of ESP-IDF's driver.
    unsafe {
        if unit == AdcUnit::One {
            sens.sar_reader1_ctrl().modify(|_, w| w.sar_sar1_clk_div().bits(1).sar_sar1_data_inv().clear_bit());
            sens.sar_meas1_mux().modify(|_, w| w.sar1_dig_force().clear_bit());
            sens.sar_meas1_ctrl2().modify(|_, w| w.meas1_start_force().set_bit().sar1_en_pad_force().set_bit());
        } else {
            sens.sar_reader2_ctrl().modify(|_, w| w.sar_sar2_clk_div().bits(1).sar_sar2_data_inv().clear_bit());
            sens.sar_meas2_mux().modify(|_, w| w.sar2_pwdet_cct().bits(4));
            sens.sar_meas2_ctrl2().modify(|_, w| w.meas2_start_force().set_bit().sar2_en_pad_force().set_bit());
        }
        // The arbiter of ADC2 prefers the Wi-Fi power detector to this driver.
        APB_SARADC::regs().arb_ctrl().modify(|_, w| {
            w.grant_force().clear_bit().fix_priority().set_bit();
            w.rtc_priority().bits(1).apb_priority().bits(0).wifi_priority().bits(2);
            w.apb_force().clear_bit().rtc_force().clear_bit().wifi_force().set_bit()
        });
    }
}
/// 12 dB for the channel.
fn attenuate(unit: AdcUnit, channel: i32) {
    let bits = 3 << (channel * 2);
    let sens = SENS::regs();
    // SAFETY: two bits for each channel, any value is valid.
    unsafe {
        if unit == AdcUnit::One {
            sens.sar_atten1().modify(|r, w| w.bits(r.bits() | bits));
        } else {
            sens.sar_atten2().modify(|r, w| w.bits(r.bits() | bits));
        }
    }
}
/// One conversion. `None` when another controller had ADC2. It takes about 20 us, longer when
/// Wi-Fi uses ADC2. If the hardware is stuck, this restarts the remote. ESP-IDF waits with interrupts off, and its
/// watchdog does the same after 300 ms. An error would be worse: the stick would keep its last value, and the remote
/// would keep sending it.
fn convert(unit: AdcUnit, pads: u16) -> Option<u32> {
    let sens = SENS::regs();
    let start = Instant::now();
    let check = || assert!(start.elapsed() < Duration::from_millis(250), "The ADC does not answer");
    // SAFETY: `pads` has one bit for each channel.
    unsafe {
        if unit == AdcUnit::One {
            let control = sens.sar_meas1_ctrl2();
            control.modify(|_, w| w.sar1_en_pad().bits(pads));
            while sens.sar_slave_addr1().read().sar_saradc_meas_status().bits() != 0 {
                check();
            }
            control.modify(|_, w| w.meas1_start_sar().clear_bit());
            control.modify(|_, w| w.meas1_start_sar().set_bit());
            while control.read().meas1_done_sar().bit_is_clear() {
                check();
            }
            Some(control.read().meas1_data_sar().bits() as u32)
        } else {
            let control = sens.sar_meas2_ctrl2();
            control.modify(|_, w| w.sar2_en_pad().bits(pads));
            control.modify(|_, w| w.meas2_start_sar().clear_bit());
            control.modify(|_, w| w.meas2_start_sar().set_bit());
            while control.read().meas2_done_sar().bit_is_clear() {
                check();
            }
            let data = control.read().meas2_data_sar().bits() as u32;
            // The two high bits tell that the arbiter refused or broke the conversion.
            (data >> 14 == 0).then_some(data)
        }
    }
}

/// Finds the offset code of a chip without factory calibration, by measuring ground, as ESP-IDF does.
/// Average of 10 searches, without the lowest and the highest.
fn self_calibrate(unit: AdcUnit) -> u32 {
    let (register, high, low): Field = if unit == AdcUnit::One { (7, 5, 5) } else { (7, 7, 7) };
    select(unit);
    // With no channel selected, the hardware uses the attenuation of channel 0.
    attenuate(unit, 0);
    write_field(register, high, low, 1);
    let mut codes = [0u32; 10];
    for code in &mut codes {
        let (mut below, mut above) = (0, 4096);
        while above - below > 1 {
            let middle = (above + below) / 2;
            set_code(unit, middle);
            if convert(unit, 0) == Some(0) { above = middle } else { below = middle }
        }
        *code = above;
    }
    write_field(register, high, low, 0);
    let sum: u32 = codes.iter().sum();
    let sum = sum - codes.iter().min().unwrap() - codes.iter().max().unwrap();
    (sum + 4) / 8
}
