pub const VOLTAGE_BINS: usize = 26;
pub const CURRENT_BINS: usize = 10;
pub const CELLS: usize = VOLTAGE_BINS * CURRENT_BINS;
pub const VERSION: u32 = 0x4345_5431;
/// Stored in NVS as raw bytes; the layout must stay as in C.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
#[repr(C)]
pub struct ChargeEstimateCell { pub seconds: u32, pub generation: u32, pub sessions: u16, pub reserved: u16 }
#[derive(Clone, PartialEq, Eq, Debug)]
#[repr(C)]
pub struct ChargeEstimateModel { pub version: u32, pub generation: u32, pub cells: [ChargeEstimateCell; CELLS] }
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
#[repr(C)]
pub struct ChargeEstimateObservation { pub elapsed_sum: u32, pub samples: u16, pub reserved: u16 }
#[derive(Clone, PartialEq, Debug)]
pub struct ChargeEstimateSession {
    pub observations: [ChargeEstimateObservation; CELLS],
    pub started_ms: u64, pub last_sample_ms: u64, pub voltage_mv: f32, pub current_ma: f32,
    pub remaining_seconds: u32, pub active: bool,
}
pub fn charge_estimator_model_reset(_model: &mut ChargeEstimateModel) { todo!() }
pub fn charge_estimator_model_valid(_model: &ChargeEstimateModel) -> bool { todo!() }
pub fn charge_estimator_session_reset(_session: &mut ChargeEstimateSession) { todo!() }
/// Single owner. True only when a completed charge changed the learned model.
#[allow(clippy::too_many_arguments)]
pub fn charge_estimator_update(
    _model: &mut ChargeEstimateModel, _session: &mut ChargeEstimateSession, _now_ms: u64, _voltage_mv: u16,
    _current_ma: u16, _powered: bool, _charging: bool, _done: bool, _fault: bool,
) -> bool { todo!() }
