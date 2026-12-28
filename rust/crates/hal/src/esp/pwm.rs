//! PWM on the LEDC low speed channels, with the register sequence of ESP-IDF's `ledc.c`.
//!
//! `esp_hal::ledc` cannot change the frequency of a running timer without borrowing it for each
//! channel, and rounds dividers down. So it only switches the peripheral on here.
//!
//! In use: channel 0/timer 0 backlight (GC9A01), 1/1 buzzer, 3/3 ACC2.
use crate::{
    EspErr, EspResult,
    ledc_clock::{Clock, ClockUse, auto_divisor},
    sync::Critical,
};
use core::ffi::CStr;
use esp_hal::{
    gpio::{AnyPin, OutputSignal, interconnect},
    ledc::Ledc,
    peripherals::LEDC,
};

const TAG: &CStr = c"ledc";

struct State {
    on: bool,
    clocks: ClockUse,
}
static STATE: Critical<State> = Critical::new(State { on: false, clocks: ClockUse::new() });

const SIGNALS: [OutputSignal; 8] = [
    OutputSignal::LEDC_LS_SIG0,
    OutputSignal::LEDC_LS_SIG1,
    OutputSignal::LEDC_LS_SIG2,
    OutputSignal::LEDC_LS_SIG3,
    OutputSignal::LEDC_LS_SIG4,
    OutputSignal::LEDC_LS_SIG5,
    OutputSignal::LEDC_LS_SIG6,
    OutputSignal::LEDC_LS_SIG7,
];

fn select_clock(clock: Clock) {
    let sel = match clock {
        Clock::Apb => 1,
        Clock::RcFast => 2,
        Clock::Xtal => 3,
    };
    // SAFETY: 1 to 3 are the valid clock sources of this field.
    LEDC::regs().conf().modify(|_, w| unsafe { w.apb_clk_sel().bits(sel) });
}
impl State {
    /// Channel registers only take effect while the controller has a clock, so give it one before
    /// the first timer is set up.
    fn power_on(&mut self) {
        if !self.on {
            // SAFETY: only this module uses the LEDC, and `on` lets this run once.
            let _ = Ledc::new(unsafe { LEDC::steal() });
            select_clock(Clock::Apb);
            self.on = true;
        }
    }
}
/// `ledc_timer_config` with `LEDC_AUTO_CLK`: sets the frequency and restarts the timer.
pub fn timer_config(timer: u8, freq_hz: u32, bits: u8) -> EspResult {
    if freq_hz == 0 || bits == 0 || bits > 14 || timer > 3 {
        crate::loge!(TAG, "freq_hz={} duty_resolution={}", freq_hz, bits);
        return Err(EspErr::INVALID_ARG);
    }
    let Some((clock, div)) = auto_divisor(freq_hz, bits) else {
        crate::loge!(
            TAG,
            "requested frequency {} and duty resolution {} can not be achieved, try reducing freq_hz or duty_resolution. div_param={}",
            freq_hz,
            bits,
            u32::MAX
        );
        return Err(EspErr::FAIL);
    };
    let claimed = STATE.with(|s| {
        s.power_on();
        let old = s.clocks.clock;
        s.clocks.claim(timer, clock).map_err(|e| (e, old))?;
        if old != Some(clock) {
            select_clock(clock);
        }
        let conf = LEDC::regs().timer(timer as usize).conf();
        // SAFETY: `div` has at most 18 bits and `bits` is at most 14, as checked above.
        conf.modify(|_, w| unsafe { w.clk_div().bits(div).duty_res().bits(bits) });
        conf.modify(|_, w| w.para_up().set_bit());
        conf.modify(|_, w| w.pause().clear_bit());
        conf.modify(|_, w| w.para_up().set_bit());
        conf.modify(|_, w| w.rst().set_bit());
        conf.modify(|_, w| w.rst().clear_bit());
        conf.modify(|_, w| w.para_up().set_bit());
        Ok(())
    });
    claimed.map_err(|(e, old)| {
        crate::loge!(TAG, "timer clock conflict, already is {:?} but attempt to {:?}", old, clock);
        e
    })
}
/// `ledc_channel_config`: connects a channel to a timer and a pin.
pub fn channel_config(channel: u8, timer: u8, pin: i32, duty: u32, invert: bool) -> EspResult {
    if channel > 7 || timer > 3 || !super::gpio::is_valid(pin) {
        return Err(EspErr::INVALID_ARG);
    }
    STATE.with(|s| {
        s.power_on();
        let ch = LEDC::regs().ch(channel as usize);
        // SAFETY: 0 is a valid start point for every resolution.
        ch.hpoint().write(|w| unsafe { w.hpoint().bits(0) });
        write_duty(channel, duty);
        // SAFETY: `timer` is 0 to 3.
        ch.conf0().modify(|_, w| unsafe { w.timer_sel().bits(timer) });
        ch.conf0().modify(|_, w| w.para_up().set_bit());
    });
    // SAFETY: the pin number is valid, and the pin tables give this pin to the caller alone.
    let pin = interconnect::OutputSignal::from(unsafe { AnyPin::steal(pin as u8) }).with_output_inverter(invert);
    SIGNALS[channel as usize].connect_to(&pin);
    pin.set_output_enable(true);
    Ok(())
}
/// `ledc_set_duty` and `ledc_update_duty`. The duty changes at the next PWM period.
pub fn set_duty(channel: u8, duty: u32) -> EspResult {
    if channel > 7 {
        return Err(EspErr::INVALID_ARG);
    }
    STATE.with(|s| {
        if !s.on {
            return Err(EspErr::INVALID_STATE);
        }
        write_duty(channel, duty);
        Ok(())
    })
}
fn write_duty(channel: u8, duty: u32) {
    let ch = LEDC::regs().ch(channel as usize);
    // SAFETY: the duty field has 15 integer and 4 fraction bits; duties are at most 2^14. The other
    // values mean one step of size 0, so a plain level without fading.
    unsafe {
        ch.duty().write(|w| w.duty().bits(duty << 4));
        ch.conf1().modify(|_, w| w.duty_inc().set_bit().duty_num().bits(1).duty_cycle().bits(1).duty_scale().bits(0));
    }
    ch.conf0().modify(|_, w| w.sig_out_en().set_bit());
    ch.conf1().modify(|_, w| w.duty_start().set_bit());
    ch.conf0().modify(|_, w| w.para_up().set_bit());
}
