//! How the speed and the utilization dial move.
//!
//! Telemetry arrives 20 times a second and jitters from sample to sample. Utilization is a peak indicator, so it
//! rises at once and only its fall is eased. Speed goes both ways, so it gets a short filter, and its text changes
//! only when the value is clearly past the shown digit.
use crate::conversion_utils::convert_kph_to_mph;

const UTILIZATION_RELEASE_MS: f32 = 200.0;
/// Below this, utilization is noise of a board at rest. Percent.
const UTILIZATION_IDLE: u8 = 2;
const SPEED_FILTER_MS: f32 = 80.0;
/// Below this, speed is noise of a parked board. km/h.
const SPEED_IDLE: f32 = 0.5;
/// How far the speed must be from the shown one to change the text, in shown digits.
const TEXT_HYSTERESIS: f32 = 0.75;
/// Small steps change the text this often at most, so that it can be read. Larger ones show at once.
const TEXT_INTERVAL_US: i64 = 175_000;
const TEXT_JUMP: f32 = 3.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Gauge {
    /// Percent.
    pub utilization: f32,
    /// km/h.
    pub speed: f32,
    /// What the text says, in the unit of the user.
    pub shown_speed: f32,
    shown_us: i64,
    /// Time of the last sample. `None` before the first one.
    last_us: Option<i64>,
}
impl Gauge {
    pub const NEW: Self = Gauge { utilization: 0.0, speed: 0.0, shown_speed: 0.0, shown_us: 0, last_us: None };

    /// The first sample shows as it is. Speed is in km/h.
    pub fn update(&mut self, utilization: u8, speed: f32, imperial: bool, now_us: i64) {
        let utilization = if utilization < UTILIZATION_IDLE { 0.0 } else { f32::from(utilization) };
        let speed = if libm::fabsf(speed) < SPEED_IDLE { 0.0 } else { speed };
        let in_user_unit = |speed| if imperial { convert_kph_to_mph(speed) } else { speed };

        let Some(last_us) = self.last_us.replace(now_us) else {
            let shown_speed = in_user_unit(speed);
            *self = Gauge { utilization, speed, shown_speed, shown_us: now_us, ..*self };
            return;
        };
        let elapsed_ms = (now_us - last_us) as f32 / 1000.0;
        let toward = |from: f32, to: f32, filter_ms| from + (to - from) * (1.0 - libm::expf(-elapsed_ms / filter_ms));
        self.utilization = utilization.max(toward(self.utilization, utilization, UTILIZATION_RELEASE_MS));
        self.speed = toward(self.speed, speed, SPEED_FILTER_MS);

        let speed = in_user_unit(self.speed);
        let steps = libm::fabsf(speed - self.shown_speed) / speed_digit(self.shown_speed);
        if steps >= TEXT_JUMP || (steps >= TEXT_HYSTERESIS && now_us - self.shown_us >= TEXT_INTERVAL_US) {
            let digit = speed_digit(speed);
            self.shown_speed = libm::roundf(speed / digit) * digit;
            self.shown_us = now_us;
        }
    }
}

/// The last digit that the text of this speed has: tenths below 10, else whole numbers.
pub fn speed_digit(speed: f32) -> f32 {
    if libm::roundf(speed * 10.0) / 10.0 >= 10.0 { 1.0 } else { 0.1 }
}
