//! Feeds the charge estimator and keeps its learned model in NVS.
use super::charge_driver::RemotePowerState;
use crate::modules::charge_estimator::*;
use crate::modules::settings_store::{nvs_read_blob, nvs_write_blob};
use crate::modules::telemetry_types::RemoteChargeState;
use crate::remote::radio_session::radio_session_run;
use alloc::boxed::Box;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use pm_hal::sync::Mutex;
use pm_hal::{EspErr, EspResult};

const TAG: &core::ffi::CStr = c"PUBREMOTE-CHARGE_TIME";
const KEY: &str = "charge_profile";

struct Estimator {
    model: ChargeEstimateModel,
    session: ChargeEstimateSession,
}
/// Used by the power task, and by startup before that task runs.
static ESTIMATOR: Mutex<Estimator> =
    Mutex::new(Estimator { model: ChargeEstimateModel::zeroed(), session: ChargeEstimateSession::new() });
static REMAINING_SECONDS: AtomicU32 = AtomicU32::new(0);
static PERSISTENCE_ENABLED: AtomicBool = AtomicBool::new(true); // Maintenance worker only.

pub fn charge_time_set_persistence_enabled(enabled: bool) {
    PERSISTENCE_ENABLED.store(enabled, SeqCst);
}

fn saved_profile(result: EspResult) {
    if let Err(e) = result {
        pm_hal::logw!(TAG, "Could not save charging profile: {}", e.name());
    }
}

pub fn charge_time_init() {
    let mut guard = ESTIMATOR.lock();
    let Estimator { model, session } = &mut *guard;
    let loaded = nvs_read_blob(KEY, ChargeEstimateModel::BYTES).is_ok_and(|blob| model.load_bytes(&blob));
    if !loaded || !charge_estimator_model_valid(model) {
        charge_estimator_model_reset(model);
    }
    charge_estimator_session_reset(session);
    REMAINING_SECONDS.store(0, SeqCst);
}

pub fn charge_time_sample(power: &RemotePowerState) {
    let mut guard = ESTIMATOR.lock();
    let Estimator { model, session } = &mut *guard;
    let learned = charge_estimator_update(
        model,
        session,
        (pm_hal::time::now_us() / 1000) as u64,
        power.voltage,
        power.current,
        power.is_powered,
        power.charge_state == RemoteChargeState::Charging,
        power.charge_state == RemoteChargeState::Done,
        power.is_fault,
    );
    REMAINING_SECONDS.store(session.remaining_seconds, SeqCst);
    // Save a stable copy on the internal maintenance stack. Only successful
    // charge completion writes flash, and the live model stays power-task-owned.
    let copy = learned.then(|| model.to_bytes());
    drop(guard);
    let Some(copy) = copy else { return };
    if copy.is_empty() {
        pm_hal::logw!(TAG, "No memory to save charging profile");
        return;
    }
    let save = move || if PERSISTENCE_ENABLED.load(SeqCst) { nvs_write_blob(KEY, &copy) } else { Ok::<(), EspErr>(()) };
    // The worker calls `saved_profile` with the result of a queued save.
    if let Err(e) = radio_session_run(Box::pin(pm_hal::exec::on_worker(save)), Box::new(saved_profile)) {
        saved_profile(Err(e));
    }
}

/// 0 means no usable estimate.
pub fn charge_time_remaining_seconds() -> u32 {
    REMAINING_SECONDS.load(SeqCst)
}

#[cfg(not(target_os = "none"))]
pub mod fake {
    use super::*;
    /// The number of charges learned (`model.generation`).
    pub fn generation() -> u32 {
        ESTIMATOR.lock().model.generation
    }
    /// Forgets the running charge, not the model.
    pub fn reset_session() {
        charge_estimator_session_reset(&mut ESTIMATOR.lock().session);
    }
}
