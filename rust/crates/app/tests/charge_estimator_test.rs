//! Port of `tests/charge_estimator_test.c`, and a comparison with the C code.
use pm_app::modules::charge_estimator::*;

struct Rig {
    model: Box<ChargeEstimateModel>,
    session: Box<ChargeEstimateSession>,
}
impl Rig {
    fn sample(&mut self, seconds: u64, voltage: u16, current: u16, done: bool) -> bool {
        self.update(seconds * 1000, voltage, current, true, !done, done, false)
    }
    #[allow(clippy::too_many_arguments)]
    fn update(&mut self, ms: u64, mv: u16, ma: u16, powered: bool, charging: bool, done: bool, fault: bool) -> bool {
        charge_estimator_update(&mut self.model, &mut self.session, ms, mv, ma, powered, charging, done, fault)
    }
    fn cycle(&mut self, start: u64, scale: u64) {
        for t in 0..=300 * scale {
            let phase = t / (60 * scale);
            let voltage = if phase < 4 { 3800 + phase as u16 * 100 } else { 4200 };
            let current = [400, 400, 300, 150, 100][phase.min(4) as usize];
            assert!(!self.sample(start + t, voltage, current, false));
        }
        assert!(self.sample(start + 300 * scale + 1, 4200, 0, true));
        assert_eq!(self.session.remaining_seconds, 0);
        assert!(!self.sample(start + 300 * scale + 2, 4200, 0, true)); // Save only once.
    }
    fn reset(&mut self) {
        charge_estimator_session_reset(&mut self.session);
    }
    fn estimate(&mut self, start: u64, voltage: u16, current: u16) -> u32 {
        self.reset();
        for t in 0..=20 {
            assert!(!self.sample(start + t, voltage, current, false));
        }
        self.session.remaining_seconds
    }
}
fn rig() -> Rig {
    let mut model = Box::new(ChargeEstimateModel::zeroed());
    charge_estimator_model_reset(&mut model);
    Rig { model, session: Box::default() }
}

#[test]
fn learning_and_adaptation() {
    let _g = pm_hal::fake::start();
    let mut r = rig();
    assert!(charge_estimator_model_valid(&r.model));
    assert_eq!(r.estimate(0, 3800, 400), 0); // No history: no estimate or placeholder.
    r.reset();
    r.cycle(100, 1);
    assert_eq!(r.model.generation, 1);
    assert!(r.estimate(1000, 3800, 400) > 200 && r.session.remaining_seconds < 300);
    assert!(r.estimate(2000, 4200, 100) > 0); // Voltage says 100%, but not finished yet.
    assert_eq!(r.estimate(3000, 3300, 400), 0); // Unobserved part of the charge curve.
    assert_eq!(r.estimate(4000, 3800, 2000), 0); // A substantially different charging rate.
    r.reset();
    r.sample(5000, 3800, 400, false);
    for t in 1..=14 {
        r.sample(5000 + t, 3800, 400, false);
    }
    assert_eq!(r.session.remaining_seconds, 0); // Let readings settle before showing history.
    r.sample(5015, 3800, 400, false);
    assert_ne!(r.session.remaining_seconds, 0);
    assert!(!r.update(5016000, 3800, 400, false, true, false, false));
    assert!(!r.session.active && r.session.remaining_seconds == 0);
    r.sample(6000, 3800, 400, false);
    assert!(!r.update(6001000, 3800, 400, true, true, false, true));
    assert!(!r.session.active);
    r.sample(6100, 3800, 400, false);
    assert!(!r.sample(6101, 3800, 0, false));
    assert!(!r.session.active && !r.sample(6102, 4200, 0, true));
    assert_eq!(r.model.generation, 1); // Interruptions do not label unfinished charges.
    r.reset();
    r.sample(6200, 3800, 400, false);
    r.sample(6211, 3800, 400, false);
    assert_eq!(r.session.started_ms, 6211000); // A missing interval begins a new segment.
    r.reset();
    r.cycle(7000, 1);
    assert_eq!(r.model.generation, 2); // Every completed charge updates the model.
    let old_estimate = r.estimate(8000, 3800, 400);
    // Seed an old range not covered by the replacement battery's charge.
    r.model.cells[0] = ChargeEstimateCell { seconds: 100, generation: r.model.generation, sessions: 1, reserved: 0 };
    r.reset();
    r.cycle(9000, 2); // A replacement takes twice as long at the same measured current.
    assert!(r.model.generation == 1 && r.model.cells[0].sessions == 0);
    assert!(r.estimate(10000, 3800, 400) > old_estimate * 3 / 2);
    // Repeated partial-to-full charges update the tail and retire untouched old ranges.
    for n in 0..9 {
        r.reset();
        for t in 0..=60 {
            r.sample(11000 + n * 100 + t, 4200, 100, false);
        }
        assert!(r.sample(11000 + n * 100 + 61, 4200, 0, true));
    }
    assert_eq!(r.estimate(13000, 3800, 400), 0);
    assert!(r.estimate(14000, 4200, 100) > 0);
    assert!(charge_estimator_model_valid(&r.model));
    r.model.version = 0;
    assert!(!charge_estimator_model_valid(&r.model));
    charge_estimator_model_reset(&mut r.model);
    r.model.cells[0] = ChargeEstimateCell { seconds: 100, generation: 1, sessions: 5, reserved: 0 };
    assert!(!charge_estimator_model_valid(&r.model));
}

#[test]
fn blob_has_the_c_struct_layout() {
    let _g = pm_hal::fake::start();
    assert_eq!(ChargeEstimateModel::BYTES, core::mem::size_of::<ChargeEstimateModel>());
    assert_eq!(ChargeEstimateModel::BYTES, 3128);
    let mut r = rig();
    r.cycle(100, 1);
    let blob = r.model.to_bytes();
    assert_eq!(blob[..8], [0x31, 0x54, 0x45, 0x43, 1, 0, 0, 0]);
    let mut copy = Box::new(ChargeEstimateModel::zeroed());
    assert!(copy.load_bytes(&blob));
    assert_eq!(copy, r.model);
    assert!(!copy.load_bytes(&blob[1..]));
}

/// The generator in `tests/tools/charge_estimator_golden.c` uses the same steps.
struct Rng(u32);
impl Rng {
    fn below(&mut self, n: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 % n
    }
}
fn fnv(mut hash: u64, bytes: &[u8]) -> u64 {
    for b in bytes {
        hash = (hash ^ *b as u64).wrapping_mul(0x100_0000_01b3);
    }
    hash
}

/// Random charges, bit for bit as the C code: filter states, estimates, model.
#[test]
fn random_curves_match_c() {
    let _g = pm_hal::fake::start();
    let golden = include_str!("../../../tests/golden/charge_estimator.txt").replace('\r', "");
    let mut out = String::new();
    for seed in 1..=40u32 {
        let mut rng = Rng(seed.wrapping_mul(2654435761));
        let mut r = rig();
        let mut now = rng.below(100000) as u64;
        for charge in 0..12 {
            let mut hash = 0xcbf29ce484222325u64;
            let mut shown = 0u32;
            let steps = 100 + rng.below(1500);
            let full = 200 + rng.below(3000);
            let first = 3000 + rng.below(1100);
            let mut learned = 0;
            for step in 0..=steps {
                now += match rng.below(400) {
                    0 => 11000,
                    1 => 10000,
                    n if n < 40 => rng.below(1000) as u64,
                    _ => 1000 + rng.below(12) as u64,
                };
                let mv = first + (4200 - first) * step / steps + rng.below(9);
                let ma = 20 + full - full * step / (steps + 1) + rng.below(30);
                let done = step == steps;
                let fault = rng.below(3000) == 0;
                let result = r.update(now, mv as u16, ma as u16, true, !done, done, fault);
                learned += result as u32;
                shown += (r.session.remaining_seconds != 0) as u32;
                hash = fnv(hash, &[result as u8, r.session.active as u8]);
                hash = fnv(hash, &r.session.remaining_seconds.to_le_bytes());
                hash = fnv(hash, &r.session.voltage_mv.to_bits().to_le_bytes());
                hash = fnv(hash, &r.session.current_ma.to_bits().to_le_bytes());
            }
            let model = fnv(0xcbf29ce484222325, &r.model.to_bytes());
            out += &format!(
                "{seed} {charge} learned={learned} shown={shown} generation={} {hash:016x} {model:016x}\n",
                r.model.generation
            );
        }
    }
    assert!(golden.lines().filter(|l| !l.contains("shown=0 ")).count() > 100);
    for (ours, c) in out.lines().zip(golden.lines()) {
        assert_eq!(ours, c);
    }
    assert_eq!(out, golden);
}
