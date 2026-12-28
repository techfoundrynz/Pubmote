use crate::{EspErr, EspResult, led_pulses};
use embassy_time::Timer;
use std::{sync::Mutex, vec::Vec};

pub use led_pulses::MAX_LEDS;

#[derive(Clone, Copy)]
struct State {
    pin: Option<i32>,
    error: Option<EspErr>,
}
static STATE: Mutex<State> = Mutex::new(State { pin: None, error: None });
static FRAMES: Mutex<Vec<(i64, Vec<[u8; 3]>)>> = Mutex::new(Vec::new());

pub struct LedStrip(());
impl LedStrip {
    pub fn new(pin: i32) -> EspResult<LedStrip> {
        if !super::gpio::is_valid(pin) {
            return Err(EspErr::INVALID_ARG);
        }
        STATE.lock().unwrap().pin = Some(pin);
        Ok(LedStrip(()))
    }
    /// Sends the colours, green, red and blue for each LED, and waits as long as the LEDs need.
    pub async fn write(&mut self, grb: &[[u8; 3]]) -> EspResult {
        if grb.len() > MAX_LEDS {
            return Err(EspErr::INVALID_ARG);
        }
        let start = super::time::now_us();
        let ticks: u64 = led_pulses::pulses(grb).map(|p| (p.first_ticks + p.low_ticks) as u64).sum();
        Timer::after_micros(ticks * 1_000_000 / led_pulses::TICK_HZ as u64).await;
        FRAMES.lock().unwrap().push((start, grb.to_vec()));
        let error = STATE.lock().unwrap().error;
        error.map_or(Ok(()), Err)
    }
}
impl Drop for LedStrip {
    fn drop(&mut self) {
        STATE.lock().unwrap().pin = None;
    }
}
pub mod fake {
    use super::*;
    pub fn reset() {
        *STATE.lock().unwrap() = State { pin: None, error: None };
        FRAMES.lock().unwrap().clear();
    }
    /// The pin while a strip exists.
    pub fn pin() -> Option<i32> {
        STATE.lock().unwrap().pin
    }
    /// Lets every write fail after the frame was recorded.
    pub fn fail_with(error: Option<EspErr>) {
        STATE.lock().unwrap().error = error;
    }
    /// The start time in us and the colours of every frame so far, which are then forgotten.
    pub fn take_frames() -> Vec<(i64, Vec<[u8; 3]>)> {
        core::mem::take(&mut *FRAMES.lock().unwrap())
    }
}
#[cfg(test)]
mod tests {
    use crate::led_pulses::*;
    #[test]
    fn signal() {
        let signal: Vec<_> = pulses(&[[0x80, 0, 0x01]]).collect();
        assert_eq!(signal.len(), 25);
        let high: Vec<_> = signal.iter().map(|p| p.first_ticks).collect();
        assert_eq!((high[0], high[1], high[22], high[23]), (9, 3, 3, 9));
        assert!(signal[..24].iter().all(|p| p.first && p.first_ticks + p.low_ticks == 12));
        assert_eq!(signal[24], Pulse { first: false, first_ticks: 1400, low_ticks: 1400 });
        assert!(pulses(&[[0; 3]; MAX_LEDS]).count() <= MAX_PULSES);
    }
    use std::vec::Vec;
}
