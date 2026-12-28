//! Learns how long a charge takes, from completed charges of this remote.
//! Port of `firmware/modules/charge_estimator`.
use alloc::vec::Vec;

pub const VOLTAGE_BINS: usize = 26;
pub const CURRENT_BINS: usize = 10;
pub const CELLS: usize = VOLTAGE_BINS * CURRENT_BINS;
pub const VERSION: u32 = 0x4345_5431;

const MAX_SESSION_SECONDS: u32 = 12 * 60 * 60;
const MAX_SAMPLE_GAP_MS: u64 = 10000;
const SETTLE_MS: u64 = 15000;
const HISTORY_SESSIONS: u16 = 4;
const MAX_HISTORY_AGE: u32 = 8;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
#[repr(C)]
pub struct ChargeEstimateCell {
    pub seconds: u32,
    pub generation: u32,
    pub sessions: u16,
    pub reserved: u16,
}
/// Stored in NVS as the raw bytes of the C struct, see [`Self::to_bytes`].
#[derive(Clone, PartialEq, Eq, Debug)]
#[repr(C)]
pub struct ChargeEstimateModel {
    pub version: u32,
    pub generation: u32,
    pub cells: [ChargeEstimateCell; CELLS],
}
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
#[repr(C)]
pub struct ChargeEstimateObservation {
    pub elapsed_sum: u32,
    pub samples: u16,
    pub reserved: u16,
}
#[derive(Clone, PartialEq, Debug)]
pub struct ChargeEstimateSession {
    pub observations: [ChargeEstimateObservation; CELLS],
    pub started_ms: u64,
    pub last_sample_ms: u64,
    pub voltage_mv: f32,
    pub current_ma: f32,
    pub remaining_seconds: u32,
    pub active: bool,
}

impl ChargeEstimateModel {
    /// `sizeof(ChargeEstimateModel)` in C, and the size of the NVS blob.
    pub const BYTES: usize = 8 + 12 * CELLS;

    /// An all-zero model. Not valid before `charge_estimator_model_reset`.
    pub const fn zeroed() -> Self {
        let cell = ChargeEstimateCell { seconds: 0, generation: 0, sessions: 0, reserved: 0 };
        ChargeEstimateModel { version: 0, generation: 0, cells: [cell; CELLS] }
    }
    /// The memory layout of the C struct (little endian). Empty without memory.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        if out.try_reserve_exact(Self::BYTES).is_err() {
            return out;
        }
        out.extend_from_slice(&self.version.to_le_bytes());
        out.extend_from_slice(&self.generation.to_le_bytes());
        for cell in &self.cells {
            out.extend_from_slice(&cell.seconds.to_le_bytes());
            out.extend_from_slice(&cell.generation.to_le_bytes());
            out.extend_from_slice(&cell.sessions.to_le_bytes());
            out.extend_from_slice(&cell.reserved.to_le_bytes());
        }
        out
    }
    /// The reverse of `to_bytes`, in place: the model is too big for a task stack.
    /// False when the size is wrong.
    pub fn load_bytes(&mut self, bytes: &[u8]) -> bool {
        if bytes.len() != Self::BYTES {
            return false;
        }
        let word = |at: usize| u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
        let half = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
        self.version = word(0);
        self.generation = word(4);
        for (i, cell) in self.cells.iter_mut().enumerate() {
            let at = 8 + 12 * i;
            cell.seconds = word(at);
            cell.generation = word(at + 4);
            cell.sessions = half(at + 8);
            cell.reserved = half(at + 10);
        }
        true
    }
}
impl ChargeEstimateSession {
    pub const fn new() -> Self {
        let none = ChargeEstimateObservation { elapsed_sum: 0, samples: 0, reserved: 0 };
        ChargeEstimateSession {
            observations: [none; CELLS],
            started_ms: 0,
            last_sample_ms: 0,
            voltage_mv: 0.0,
            current_ma: 0.0,
            remaining_seconds: 0,
            active: false,
        }
    }
}
impl Default for ChargeEstimateSession {
    fn default() -> Self {
        Self::new()
    }
}

pub fn charge_estimator_model_reset(model: &mut ChargeEstimateModel) {
    // Field by field: a whole struct value would first be built on the stack.
    model.version = VERSION;
    model.generation = 0;
    model.cells.fill(ChargeEstimateCell::default());
}

pub fn charge_estimator_model_valid(model: &ChargeEstimateModel) -> bool {
    model.version == VERSION
        && model.cells.iter().all(|cell| {
            !(cell.sessions > HISTORY_SESSIONS
                || cell.generation > model.generation
                || cell.seconds > MAX_SESSION_SECONDS
                || (cell.sessions == 0 && cell.seconds != 0)
                || (cell.sessions != 0 && (cell.seconds == 0 || cell.generation == 0)))
        })
}

pub fn charge_estimator_session_reset(session: &mut ChargeEstimateSession) {
    session.observations.fill(ChargeEstimateObservation::default());
    session.started_ms = 0;
    session.last_sample_ms = 0;
    session.voltage_mv = 0.0;
    session.current_ma = 0.0;
    session.remaining_seconds = 0;
    session.active = false;
}

fn cell_index(voltage: f32, current: f32) -> usize {
    let voltage_bin = (((voltage - 3000.0 + 25.0) / 50.0) as u32 as usize).min(VOLTAGE_BINS - 1);
    const THRESHOLDS: [f32; CURRENT_BINS - 1] = [80.0, 130.0, 180.0, 260.0, 380.0, 550.0, 800.0, 1200.0, 2000.0];
    let current_bin = THRESHOLDS.iter().take_while(|&&t| current >= t).count();
    voltage_bin * CURRENT_BINS + current_bin
}

fn relevant(model_generation: u32, cell: &ChargeEstimateCell) -> bool {
    cell.sessions != 0 && model_generation.wrapping_sub(cell.generation) <= MAX_HISTORY_AGE
}

/// Seconds from the average moment of this observation to the end of the charge.
fn seconds_left(duration: u32, sample: &ChargeEstimateObservation) -> u32 {
    duration.wrapping_sub(sample.elapsed_sum / sample.samples as u32)
}

fn finish_session(model: &mut ChargeEstimateModel, session: &ChargeEstimateSession, duration: u32) -> bool {
    let (mut observations, mut compared, mut changed) = (0u32, 0u32, 0u32);
    for (sample, cell) in session.observations.iter().zip(&model.cells) {
        if sample.samples < 5 {
            continue;
        }
        observations += 1;
        let seconds = seconds_left(duration, sample);
        if !relevant(model.generation, cell) || seconds < 60 || cell.seconds < 60 {
            continue;
        }
        compared += 1;
        let (new, old) = (seconds as u64, cell.seconds as u64);
        if new * 10 > old * 16 || new * 16 < old * 10 {
            changed += 1;
        }
    }
    if observations == 0 {
        return false;
    }
    // A consistently different profile can indicate a replacement battery. Drop
    // uncovered old ranges too, rather than mixing two different batteries.
    if (compared >= 3 && changed * 4 >= compared * 3) || model.generation == u32::MAX {
        charge_estimator_model_reset(model);
    }
    model.generation += 1;
    let generation = model.generation;
    for (sample, cell) in session.observations.iter().zip(&mut model.cells) {
        if sample.samples < 5 {
            continue;
        }
        let seconds = seconds_left(duration, sample);
        let weight = if relevant(generation, cell) { cell.sessions } else { 0 };
        cell.seconds = cell.seconds.wrapping_mul(weight as u32).wrapping_add(seconds) / (weight as u32 + 1);
        cell.sessions = if weight < HISTORY_SESSIONS { weight + 1 } else { HISTORY_SESSIONS };
        cell.generation = generation;
    }
    true
}

/// `value += alpha * (sample - value)`. The C compiler turns this into one fused
/// `madd.s`, which rounds once; `fmaf` keeps the result bit for bit the same.
fn low_pass(value: f32, alpha: f32, sample: u16) -> f32 {
    libm::fmaf(alpha, sample as f32 - value, value)
}

/// Single owner. True only when a completed charge changed the learned model.
#[allow(clippy::too_many_arguments)]
pub fn charge_estimator_update(
    model: &mut ChargeEstimateModel,
    session: &mut ChargeEstimateSession,
    now_ms: u64,
    voltage_mv: u16,
    current_ma: u16,
    powered: bool,
    charging: bool,
    done: bool,
    fault: bool,
) -> bool {
    session.remaining_seconds = 0;
    let valid_voltage = (3000..=4350).contains(&voltage_mv);
    if !powered || fault || !valid_voltage || (session.active && now_ms < session.last_sample_ms) {
        charge_estimator_session_reset(session);
        return false;
    }
    if done {
        let duration = if session.active { (now_ms - session.started_ms) / 1000 } else { 0 };
        let learned = session.active
            && now_ms - session.last_sample_ms <= MAX_SAMPLE_GAP_MS
            && (60..=MAX_SESSION_SECONDS as u64).contains(&duration)
            && finish_session(model, session, duration as u32);
        charge_estimator_session_reset(session);
        return learned;
    }
    if !charging || !(25..=5056).contains(&current_ma) {
        charge_estimator_session_reset(session);
        return false;
    }
    if !session.active || now_ms - session.last_sample_ms > MAX_SAMPLE_GAP_MS {
        charge_estimator_session_reset(session);
        session.active = true;
        session.started_ms = now_ms;
        session.last_sample_ms = now_ms;
        session.voltage_mv = voltage_mv as f32;
        session.current_ma = current_ma as f32;
        return false;
    }
    let elapsed_ms = now_ms - session.started_ms;
    if elapsed_ms / 1000 > MAX_SESSION_SECONDS as u64 {
        charge_estimator_session_reset(session);
        return false;
    }
    let dt = now_ms - session.last_sample_ms;
    if dt >= 1000 {
        let voltage_alpha = dt as f32 / (5000.0 + dt as f32);
        let current_alpha = dt as f32 / (10000.0 + dt as f32);
        session.voltage_mv = low_pass(session.voltage_mv, voltage_alpha, voltage_mv);
        session.current_ma = low_pass(session.current_ma, current_alpha, current_ma);
        session.last_sample_ms = now_ms;
        if elapsed_ms >= SETTLE_MS {
            let observation = &mut session.observations[cell_index(session.voltage_mv, session.current_ma)];
            observation.elapsed_sum = observation.elapsed_sum.wrapping_add((elapsed_ms / 1000) as u32);
            observation.samples = observation.samples.wrapping_add(1);
        }
    }
    if elapsed_ms >= SETTLE_MS {
        let cell = &model.cells[cell_index(session.voltage_mv, session.current_ma)];
        if relevant(model.generation, cell) {
            session.remaining_seconds = cell.seconds;
        }
    }
    false
}
