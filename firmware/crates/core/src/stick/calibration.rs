//! The steps of a stick calibration. The page feeds it readings and shows what comes out.
use super::{AxisCalibration, STICK_DEADBAND, STICK_DEADBAND_MAX, STICK_MAX_VAL, convert_adc_to_axis};

/// The stick is at rest when this many readings in a row lie within `STEADY_SPREAD`.
pub const STEADY_SAMPLES: usize = 8;
/// More than the noise of the ADC, and less than a moving hand.
const STEADY_SPREAD: i32 = 80;
/// The way that each side needs. With less, the smallest touch would be full speed, and with none the side is dead.
pub const MIN_TRAVEL: i32 = 250;
const HALF_RANGE: f32 = STICK_MAX_VAL as f32 / 2.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    /// The stick is let go, to find its center.
    Center,
    /// It goes to all ends.
    Range,
    /// It is pushed and let go, to see how far from the center it comes to rest.
    Deadzone,
    /// It works as it will after saving.
    Test,
}

#[derive(Clone, Copy, Debug)]
struct Axis {
    calibration: AxisCalibration,
    recent: [i32; STEADY_SAMPLES],
}
impl Axis {
    fn last(&self) -> i32 {
        self.recent[STEADY_SAMPLES - 1]
    }
    /// The lowest and the highest of the recent readings.
    fn spread(&self) -> (i32, i32) {
        self.recent.iter().fold((i32::MAX, i32::MIN), |(low, high), value| (low.min(*value), high.max(*value)))
    }
    fn travel(&self) -> [i32; 2] {
        [self.calibration.mid - self.calibration.min, self.calibration.max - self.calibration.mid]
    }
    fn clear_range(&mut self) {
        (self.calibration.min, self.calibration.max) = (self.calibration.mid, self.calibration.mid);
    }
}

/// How the page draws an axis. All positions go from -1 to 1, and up and right are positive.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct AxisView {
    pub position: f32,
    /// What the stick has reached so far.
    pub low: f32,
    pub high: f32,
    pub low_found: bool,
    pub high_found: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct StickCalibration {
    step: Step,
    /// X and Y. `None`: the remote does not have it.
    axes: [Option<Axis>; 2],
    /// Readings in this step, up to `STEADY_SAMPLES`.
    samples: usize,
}
impl StickCalibration {
    /// Keeps the expo and the direction of the present calibration.
    pub fn new(axes: [Option<AxisCalibration>; 2]) -> Self {
        let axis = |calibration| Axis { calibration, recent: [0; STEADY_SAMPLES] };
        StickCalibration { step: Step::Center, axes: axes.map(|a| a.map(axis)), samples: 0 }
    }
    pub fn step(&self) -> Step {
        self.step
    }
    pub fn result(&self) -> [Option<AxisCalibration>; 2] {
        self.axes.map(|axis| axis.map(|axis| axis.calibration))
    }
    fn axes(&self) -> impl Iterator<Item = &Axis> {
        self.axes.iter().flatten()
    }
    pub fn sample(&mut self, readings: [u16; 2]) {
        self.samples = (self.samples + 1).min(STEADY_SAMPLES);
        for (axis, reading) in self.axes.iter_mut().zip(readings) {
            let Some(axis) = axis else { continue };
            axis.recent.rotate_left(1);
            axis.recent[STEADY_SAMPLES - 1] = reading as i32;
            if self.step == Step::Range {
                axis.calibration.min = axis.calibration.min.min(reading as i32);
                axis.calibration.max = axis.calibration.max.max(reading as i32);
            }
        }
        if self.step == Step::Deadzone && self.is_steady() {
            self.widen_deadzone();
        }
    }
    pub fn is_steady(&self) -> bool {
        self.samples == STEADY_SAMPLES
            && self.axes().all(|axis| {
                let (low, high) = axis.spread();
                high - low <= STEADY_SPREAD
            })
    }
    /// The shortest way from the center to an end.
    fn shortest_travel(&self) -> i32 {
        self.axes().flat_map(Axis::travel).min().unwrap_or(0)
    }
    fn widen_deadzone(&mut self) {
        let travel = self.shortest_travel();
        let rest = self.axes().map(|axis| {
            let (low, high) = axis.spread();
            (axis.calibration.mid - low).max(high - axis.calibration.mid)
        });
        let rest = rest.max().unwrap_or(0);
        // Farther out, a finger holds the stick.
        if rest < travel * 3 / 10 {
            self.set_deadzone(rest.min(travel / 4).min(STICK_DEADBAND_MAX), false);
        }
    }
    fn set_deadzone(&mut self, deadband: i32, shrink: bool) {
        for axis in self.axes.iter_mut().flatten() {
            let present = if shrink { STICK_DEADBAND } else { axis.calibration.deadband };
            axis.calibration.deadband = present.max(deadband);
        }
    }
    /// Part of the way in which the stick counts as let go, from 0 to 1.
    pub fn deadzone(&self) -> f32 {
        let deadband = self.axes().map(|axis| axis.calibration.deadband).next().unwrap_or(0);
        deadband as f32 / self.shortest_travel().max(1) as f32
    }
    /// Whether the step has what it needs.
    pub fn is_ready(&self) -> bool {
        match self.step {
            Step::Center => self.is_steady(),
            Step::Range => self.shortest_travel() >= MIN_TRAVEL,
            Step::Deadzone | Step::Test => true,
        }
    }
    /// Goes on, if the step is ready.
    pub fn next(&mut self) {
        if !self.is_ready() {
            return;
        }
        match self.step {
            Step::Center => {
                for axis in self.axes.iter_mut().flatten() {
                    axis.calibration.mid = axis.recent.iter().sum::<i32>() / STEADY_SAMPLES as i32;
                }
                self.axes.iter_mut().flatten().for_each(Axis::clear_range);
                self.start(Step::Range);
            }
            Step::Range => {
                self.set_deadzone(0, true);
                self.start(Step::Deadzone);
            }
            Step::Deadzone => self.start(Step::Test),
            Step::Test => {}
        }
    }
    /// To the step before, which keeps what it has. False at the first step.
    pub fn back(&mut self) -> bool {
        match self.step {
            Step::Center => return false,
            Step::Range => self.start(Step::Center),
            Step::Deadzone => self.start(Step::Range),
            Step::Test => self.start(Step::Deadzone),
        }
        true
    }
    fn start(&mut self, step: Step) {
        // The last reading stays, to have something to show.
        (self.step, self.samples) = (step, self.samples.min(1));
    }
    pub fn view(&self) -> [AxisView; 2] {
        self.axes.map(|axis| axis.map_or(AxisView::default(), |axis| self.view_axis(&axis)))
    }
    fn view_axis(&self, axis: &Axis) -> AxisView {
        let c = axis.calibration;
        let [below, above] = axis.travel();
        let offset = axis.last() - c.mid;
        let view = match self.step {
            _ if self.samples == 0 => AxisView::default(),
            Step::Center => AxisView { position: axis.last() as f32 / HALF_RANGE - 1.0, ..Default::default() },
            Step::Range => AxisView {
                position: offset as f32 / HALF_RANGE,
                low: -below as f32 / HALF_RANGE,
                high: above as f32 / HALF_RANGE,
                low_found: below >= MIN_TRAVEL,
                high_found: above >= MIN_TRAVEL,
            },
            Step::Deadzone => {
                let way = if offset < 0 { below } else { above };
                AxisView { position: offset as f32 / way.max(1) as f32, ..Default::default() }
            }
            Step::Test => {
                return AxisView { position: convert_adc_to_axis(axis.last(), &c), ..Default::default() };
            }
        };
        if !c.invert {
            return view;
        }
        let AxisView { position, low, high, low_found, high_found } = view;
        AxisView { position: -position, low: -high, high: -low, low_found: high_found, high_found: low_found }
    }
}
