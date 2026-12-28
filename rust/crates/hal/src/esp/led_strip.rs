//! WS2812 LEDs on the RMT, with the timing of Espressif's `led_strip`.
use super::gpio;
use crate::{EspErr, EspResult, led_pulses};
use alloc::boxed::Box;
use esp_hal::{
    Async,
    gpio::{AnyPin, Level},
    peripherals::{RMT, RMT_CH0, RMT_CH1, RMT_CH2},
    rmt::{PulseCode, Rmt, RmtConfig, TxChannel, TxConfig},
    time::Rate,
};

pub use led_pulses::MAX_LEDS;

pub struct LedStrip {
    channel: TxChannel<'static, Async>,
    pin: i32,
}
// SAFETY: like the I2C driver, the channel's interrupt only wakes the waiting task, on whichever core.
unsafe impl Send for LedStrip {}
impl LedStrip {
    /// Call it once: the driver that all channels share is never freed.
    pub fn new(pin: i32) -> EspResult<LedStrip> {
        if !gpio::is_valid(pin) {
            return Err(EspErr::INVALID_ARG);
        }
        // SAFETY: only this module uses the RMT, and the board gives this pin to the LEDs alone.
        let (rmt, pin_driver) = unsafe { (RMT::steal(), AnyPin::steal(pin as u8)) };
        let rmt = Rmt::new(rmt, RmtConfig::default()).map_err(|_| EspErr::FAIL)?.into_async();
        let rmt = Box::leak(Box::new(rmt));
        // SAFETY: as above. The RAM of three channels holds all pulses, so a late interrupt cannot break
        // the signal.
        let channels = unsafe { (RMT_CH0::steal(), RMT_CH1::steal(), RMT_CH2::steal()) };
        let config = TxConfig::default().with_tick_rate(Some(Rate::from_hz(led_pulses::TICK_HZ)));
        let channel = rmt.async_tx_channel(channels, config).map_err(|_| EspErr::FAIL)?.with_pin(pin_driver);
        Ok(LedStrip { channel, pin })
    }
    /// Sends the colours, green, red and blue for each LED, and waits until the LEDs show them.
    pub async fn write(&mut self, grb: &[[u8; 3]]) -> EspResult {
        if grb.len() > MAX_LEDS {
            return Err(EspErr::INVALID_ARG);
        }
        let mut codes = [PulseCode::default(); led_pulses::MAX_PULSES];
        let mut count = 0;
        for pulse in led_pulses::pulses(grb) {
            codes[count] = PulseCode::new(pulse.first.into(), pulse.first_ticks, Level::Low, pulse.low_ticks);
            count += 1;
        }
        self.channel.transmit_async(&codes[..count]).await.map_err(|_| EspErr::FAIL)
    }
}
impl Drop for LedStrip {
    fn drop(&mut self) {
        gpio::reset_pin(self.pin);
    }
}
