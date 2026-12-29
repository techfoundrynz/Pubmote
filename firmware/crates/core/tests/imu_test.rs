//! The motion detectors: golden traces and the ports of `tests/movement_detector_test.c`,
//! `tests/raise_detector_test.c` and `tests/imu/brightness_switch_test.cpp`.
mod common;
use common::*;
use pm_core::imu::{brightness_switch::*, gestures::*, movement_detector::*, raise_detector::*, types::*};

#[test]
fn detectors_match_the_c_code_bit_by_bit() {
    let text = golden("detectors.txt");
    let mut states = records(&text, "state");
    let mut runs = 0;
    for r in records(&text, "run") {
        let run: u32 = r[0].parse().unwrap();
        let mut random = Lcg(run * 7919);
        let (mut m, mut d) = (MovementDetector::default(), RaiseDetector::default());
        let (mut x, mut y, mut z, mut tx, mut ty, mut tz) = (0.0f32, 0.0f32, 1.0f32, 0.0f32, 0.0f32, 1.0f32);
        let (mut now, mut moves, mut raises, mut was) = (0u64, 0, 0, false);
        let mut hash = Fnv::default();
        for i in 0..20000 {
            let k = random.next();
            now += if k % 97 == 0 { 100 + (k >> 8) % 900 } else { 45 + (k >> 8) % 12 } as u64;
            if k % 41 == 0 {
                tx = (random.next() % 2001) as f32 / 1000.0 - 1.0;
                ty = (random.next() % 2001) as f32 / 1000.0 - 1.0;
                tz = (random.next() % 2401) as f32 / 1000.0 - 1.0;
            }
            // Merged by GCC in the generator.
            x = libm::fmaf(tx - x, 0.25, x);
            y = libm::fmaf(ty - y, 0.25, y);
            z = libm::fmaf(tz - z, 0.25, z);
            let mut ax = x + (random.next() % 41) as f32 / 1000.0 - 0.02;
            let mut az = z;
            if k % 211 == 0 {
                az = 3.0;
            }
            if k % 503 == 0 {
                ax = f32::NAN;
            }
            let valid = k % 53 != 0;
            let moved = m.update(now, ax, y, az, valid);
            let up = d.update(now, ax, y, az, valid);
            moves += moved as u32;
            raises += (up && !was) as u32;
            was = up;
            hash.add(moved as u32 | (up as u32) << 1);
            for f in [m.baseline_x, m.baseline_y, m.baseline_z, d.gravity_x, d.gravity_y, d.gravity_z] {
                hash.add_f32(f);
            }
            hash.add(d.armed as u32 | (d.initialized as u32) << 1 | (m.moving as u32) << 2 | (m.emitted as u32) << 3);
            if i == 9 || i == 99 {
                let s = states.next().unwrap();
                assert_eq!([s[0], s[1]], [run.to_string(), i.to_string()]);
                let bits = [m.baseline_x, d.gravity_x, d.gravity_z].map(bits_of);
                assert_eq!(bits, [2, 3, 4].map(|j| hex32(s[j])), "run {run} sample {i}");
            }
        }
        let got = [run.to_string(), moves.to_string(), raises.to_string(), format!("{:016x}", hash.0)];
        assert_eq!(got.to_vec(), r);
        runs += 1;
    }
    assert_eq!(runs, 24);
}

#[test]
fn movement_detector() {
    let mut state = MovementDetector::default();
    // Face-up on a charger, including small vibration, never emits movement.
    for t in (0..=60000).step_by(50) {
        assert!(!state.update(t, if t % 100 != 0 { 0.02 } else { -0.02 }, 0.0, 1.0, true));
    }
    // A pickup with unchanged orientation triggers after two samples.
    assert!(!state.update(60050, 0.6, 0.0, 1.0, true));
    assert!(state.update(60100, 0.6, 0.0, 1.0, true));
    assert!(!state.update(60150, 0.6, 0.0, 1.0, true));
    for t in (60200..=64000).step_by(50) {
        assert!(!state.update(t, 0.6, 0.0, 1.0, true));
    }
    // Rotation is movement too; neither a particular face nor gravity magnitude is required.
    assert!(!state.update(64050, 0.0, 1.0, 0.0, true));
    assert!(state.update(64100, 0.0, 1.0, 0.0, true));
    // Fresh samples after an outage seed the baseline without waking.
    assert!(!state.update(65000, 0.0, 0.0, -1.0, true));
    assert!(!state.update(65050, 0.0, 0.0, -1.0, true));
    // One isolated spike and invalid samples cannot trigger wake.
    assert!(!state.update(65100, 1.0, 0.0, -1.0, true));
    assert!(!state.update(65150, 0.0, 0.0, -1.0, true));
    assert!(!state.update(65200, f32::NAN, 0.0, 0.0, true));
    assert!(!state.update(65250, 1.0, 0.0, -1.0, false));
    assert!(!state.update(66000, 0.0, 0.0, -1.0, true));
    assert!(!state.update(66050, 0.0, 0.0, -0.4, true));
    assert!(!state.update(66100, 0.0, 0.0, -0.4, false));
    assert!(!state.update(66150, 0.0, 0.0, -0.4, true));
    assert!(state.update(66200, 0.0, 0.0, -0.4, true));
}

#[derive(Default)]
struct Remote {
    state: RaiseDetector,
    now: u64,
    previous: bool,
    transitions: u32,
}
impl Remote {
    fn sample(&mut self, x: f32, y: f32, z: f32, valid: bool, dt: u64) {
        self.now += dt;
        let raised = self.state.update(self.now, x, y, z, valid);
        self.transitions += (raised != self.previous) as u32;
        self.previous = raised;
    }
    fn pose(&mut self, z: f32, ms: u32) {
        for _ in (0..ms).step_by(50) {
            self.sample((1.0 - z * z).sqrt(), 0.0, z, true, 50);
        }
    }
    fn raised() -> Self {
        let mut r = Self::default();
        r.pose(0.0, 1500);
        r.pose(0.9, 1000);
        assert!(r.state.raised);
        r
    }
}
#[test]
fn booting_on_a_table_never_raises() {
    let mut r = Remote::default();
    r.pose(1.0, 20000);
    assert!(!r.state.raised && r.transitions == 0);
}
#[test]
fn raise_hold_still_and_lower() {
    // Held beyond the old 3-second table cutoff.
    let mut r = Remote::raised();
    r.pose(0.9, 5000);
    assert!(r.state.raised);
    r.pose(0.0, 1000);
    assert!(!r.state.raised && r.transitions == 2);
}
#[test]
fn hysteresis_ignores_jitter_around_the_old_cutoff() {
    let mut r = Remote::raised();
    for i in 0..100 {
        r.pose(if i % 2 != 0 { 0.69 } else { 0.71 }, 50);
    }
    assert!(r.state.raised && r.transitions == 1);
}
#[test]
fn the_pose_has_no_dwell_timer() {
    let mut r = Remote::default();
    r.pose(0.0, 100);
    r.pose(0.9, 50);
    assert!(r.state.raised && r.transitions == 1);
    r.pose(0.0, 50);
    assert!(!r.state.raised && r.transitions == 2);
    r.pose(0.9, 50);
    assert!(r.state.raised && r.transitions == 3);
}
#[test]
fn a_pickup_in_the_same_orientation_raises_for_a_limited_time() {
    let mut r = Remote::default();
    r.pose(1.0, 1500);
    r.sample(0.0, 0.0, 1.19, true, 50);
    r.pose(1.0, 1000);
    assert!(r.state.raised);
    // The bounded reading window expires and a stationary pose cannot retrigger.
    r.pose(1.0, 20000);
    assert!(!r.state.raised && r.transitions == 2);
    r.pose(1.0, 5000);
    assert!(!r.state.raised && r.transitions == 2);
}
#[test]
fn invalid_nan_and_shock_samples_cannot_raise() {
    let mut r = Remote::default();
    r.pose(0.0, 1500);
    for (x, z, valid) in [(0.0, 1.0, false), (f32::NAN, 1.0, true), (0.0, 3.0, true)] {
        (0..30).for_each(|_| r.sample(x, 0.0, z, valid, 50));
    }
    r.pose(1.0, 1000);
    assert!(!r.state.raised);
}
#[test]
fn only_a_long_sensor_outage_lowers() {
    let mut r = Remote::raised();
    (0..4).for_each(|_| r.sample(0.0, 0.0, 0.0, false, 50));
    assert!(r.state.raised);
    r.pose(0.9, 500);
    assert!(r.state.raised);
    (0..15).for_each(|_| r.sample(0.0, 0.0, 0.0, false, 50));
    assert!(!r.state.raised);
}
#[test]
fn a_gap_is_not_a_pickup() {
    let mut r = Remote::default();
    r.pose(0.0, 1000);
    r.sample(0.0, 0.0, 1.0, true, 2000);
    r.pose(1.0, 1000);
    assert!(!r.state.raised);
}

#[test]
fn brightness_switch_ignores_bouncing() {
    let mut state = BrightnessSwitch::default();
    let mut active = false;
    let mut request = |state: &mut BrightnessSwitch, desired: bool, ms| {
        let changed = state.should_change(active as u16, desired as u16, ms);
        if changed {
            active = desired;
        }
        (changed, active)
    };
    // First change is immediate, even at startup; identical requests do nothing.
    assert_eq!(request(&mut state, true, 0), (true, true));
    assert_eq!(request(&mut state, true, 50), (false, true));
    // Bounce both ways inside the window without changing the display.
    assert_eq!(request(&mut state, false, 100), (false, true));
    assert_eq!(request(&mut state, true, 200), (false, true));
    assert_eq!(request(&mut state, false, 499), (false, true));
    // Returning to the original state leaves no delayed opposite change queued.
    assert_eq!(request(&mut state, true, 500), (false, true));
    // A fresh request after the window applies immediately, with no pose dwell.
    assert_eq!(request(&mut state, false, 550), (true, false));
    assert_eq!(request(&mut state, true, 600), (false, false));
    assert_eq!(request(&mut state, false, 700), (false, false));
    assert_eq!(request(&mut state, true, 1049), (false, false));
    assert_eq!(request(&mut state, false, 1050), (false, false));
    assert_eq!(request(&mut state, true, 1100), (true, true));
    // A persistent opposite request is retried from the latest state at 500 ms;
    // suppressed samples do not restart the bounce window.
    for ms in (1150..1600).step_by(50) {
        assert_eq!(request(&mut state, false, ms), (false, true));
    }
    assert_eq!(request(&mut state, false, 1600), (true, false));
    // Entering a new Stats session resets the switch guard.
    state.reset();
    assert_eq!(request(&mut state, true, 1650), (true, true));

    state.reset();
    assert!(state.should_change(100, 50, 0));
    assert!(!state.should_change(50, 100, 499));
    assert!(state.should_change(50, 100, 500));
}
#[test]
fn gestures_come_in_order() {
    let mut gestures = Gestures::default();
    let mut sample = |ms, x, z, event| {
        let data = ImuData { accel_x: x, accel_z: z, accel_valid: true, event, ..Default::default() };
        gestures.update(&data, ms).collect::<Vec<_>>()
    };
    assert_eq!(sample(0, 1.0, 0.0, ImuEvent::None), [ImuGesture::Lowered]);
    assert_eq!(sample(50, 0.0, 1.0, ImuEvent::Tap), [ImuGesture::Raised]);
    let all = [ImuGesture::DoubleTap, ImuGesture::Moved, ImuGesture::Raised];
    assert_eq!(sample(100, 0.0, 1.0, ImuEvent::DoubleTap), all);
}
