//! Sets the level of the motion sensor, from a remote that lies flat and still.
use libm::{acosf, sqrtf};

/// Half a second of readings.
const SAMPLES: usize = 10;
/// More than the noise of the sensor, in g, and less than the slowest turn by a hand.
const STEADY_SPREAD: f32 = 0.03;
/// Cosine of the largest angle that the mounting of the chip and a bad table explain: 12 degrees.
const FLAT: f32 = 0.978;
/// A press of the button moves the remote, so a level counts for this many readings after the remote lay still.
const KEEP: u8 = 15;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pose {
    /// It can be set now.
    Flat,
    Moving,
    Tilted,
    /// The screen points down.
    FaceDown,
}

/// Readings are in g and in the axes of the chip.
pub struct LevelFinder {
    /// The chip sits upside down on this board.
    chip_down: bool,
    recent: [[f32; 3]; SAMPLES],
    count: usize,
    level: Option<([f32; 3], u8)>,
}
impl LevelFinder {
    pub fn new(chip_down: bool) -> Self {
        LevelFinder { chip_down, recent: [[0.0; 3]; SAMPLES], count: 0, level: None }
    }
    pub fn sample(&mut self, reading: [f32; 3]) -> Pose {
        self.recent.rotate_left(1);
        self.recent[SAMPLES - 1] = reading;
        self.count = (self.count + 1).min(SAMPLES);
        let pose = self.pose(reading);
        self.level = match self.level {
            _ if pose == Pose::Flat => Some((self.average(), KEEP)),
            Some((level, left)) if left > 1 && pose == Pose::Moving => Some((level, left - 1)),
            _ => None,
        };
        pose
    }
    fn pose(&self, reading: [f32; 3]) -> Pose {
        let up = if self.chip_down { -reading[2] } else { reading[2] };
        let up = up / length(reading).max(0.01);
        if up < -0.5 {
            Pose::FaceDown
        } else if up < FLAT {
            Pose::Tilted
        } else if self.is_steady() {
            Pose::Flat
        } else {
            Pose::Moving
        }
    }
    fn is_steady(&self) -> bool {
        let spread = |axis: usize| {
            let values = self.recent.iter().map(|reading| reading[axis]);
            values.clone().fold(f32::MIN, f32::max) - values.fold(f32::MAX, f32::min)
        };
        self.count == SAMPLES
            && (0..3).all(|axis| spread(axis) <= STEADY_SPREAD)
            && (0.85..1.15).contains(&length(self.average()))
    }
    fn average(&self) -> [f32; 3] {
        core::array::from_fn(|axis| self.recent.iter().map(|reading| reading[axis]).sum::<f32>() / SAMPLES as f32)
    }
    /// The offsets with which the present position is level. `None`: it does not lie flat and still.
    pub fn offsets(&self) -> Option<[f32; 3]> {
        let ([x, y, z], _) = self.level?;
        Some([x, y, z - if self.chip_down { -1.0 } else { 1.0 }])
    }
}
fn length([x, y, z]: [f32; 3]) -> f32 {
    sqrtf(x * x + y * y + z * z)
}
/// The angle between the screen and the horizon, in degrees. Readings are in the axes of the remote.
pub fn tilt_degrees(reading: [f32; 3]) -> f32 {
    acosf((reading[2] / length(reading).max(0.01)).clamp(-1.0, 1.0)).to_degrees()
}
