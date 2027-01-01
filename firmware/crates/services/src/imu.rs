use core::{
    ffi::CStr,
    mem::swap,
    ptr::fn_addr_eq,
    sync::atomic::{AtomicBool, Ordering::SeqCst},
};
use embassy_futures::select::{Either3, select3};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, mutex::Mutex, signal::Signal};
use pm_board::{IMU_ENABLED, QMI8658_ADDR};
use pm_core::imu::gestures::Gestures;
use pm_core::imu::types::{ImuData, ImuEvent};
use pm_drivers::qmi8658::Qmi8658;
use pm_hal::{
    EspErr, EspResult,
    bus::I2cBus,
    loge, logi,
    sync::Critical,
    time::{self, delay_ticks},
};
use pm_settings::{state::settings_get_imu, types::ImuCalibrationSettings};

pub use pm_core::imu::gestures::ImuGesture;

const TAG: &CStr = c"PUBMOTE-IMU";
/// Set it to `true` to log every sample as CSV for `raise_trace_replay`.
const DEBUG_IMU: bool = false;

pub type ImuGestureCb = fn(ImuGesture);

const MAX_IMU_CALLBACKS: usize = 4;
static GESTURE_CALLBACKS: Critical<[Option<ImuGestureCb>; MAX_IMU_CALLBACKS]> =
    Critical::new([None; MAX_IMU_CALLBACKS]);

pub fn imu_register_gesture_callback(cb: ImuGestureCb) -> EspResult {
    if !IMU_ENABLED {
        return Err(EspErr::NOT_SUPPORTED);
    }
    GESTURE_CALLBACKS.with(|slots| {
        for slot in slots {
            match *slot {
                Some(old) if fn_addr_eq(old, cb) => return Ok(()), // already registered
                Some(_) => {}
                None => {
                    *slot = Some(cb);
                    return Ok(());
                }
            }
        }
        Err(EspErr::NO_MEM)
    })
}
pub fn imu_unregister_gesture_callback(cb: ImuGestureCb) -> EspResult {
    if !IMU_ENABLED {
        return Err(EspErr::NOT_SUPPORTED);
    }
    GESTURE_CALLBACKS.with(|slots| {
        let slot = slots.iter_mut().find(|slot| slot.is_some_and(|old| fn_addr_eq(old, cb)));
        slot.map(|slot| *slot = None).ok_or(EspErr::NOT_FOUND)
    })
}
fn trigger_gesture_callbacks(gesture: ImuGesture) {
    // Called without the lock, so a callback may register or unregister.
    for cb in GESTURE_CALLBACKS.get().into_iter().flatten() {
        cb(gesture);
    }
}

/// The lock also keeps `imu_deinit` from cutting a transfer in two.
static SENSOR: Mutex<CriticalSectionRawMutex, Qmi8658<I2cBus>> =
    Mutex::new(Qmi8658::new(I2cBus { timeout_ms: 500 }, QMI8658_ADDR as u8));
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// The last reading of the task, in the axes of the chip.
static LATEST: Critical<Option<ImuData>> = Critical::new(None);

async fn imu_driver_init() -> EspResult {
    if !IMU_ENABLED {
        return Err(EspErr::NOT_SUPPORTED);
    }
    logi!(TAG, "Initializing QMI8658 IMU driver");
    let result = SENSOR.lock().await.init().await;
    ACTIVE.store(result.is_ok(), SeqCst);
    result.map_err(|_| EspErr::FAIL)
}
/// True while the sensor works.
pub fn imu_driver_is_initialized() -> bool {
    ACTIVE.load(SeqCst)
}
/// A new reading in the axes of the chip.
pub async fn imu_driver_get_raw_data() -> ImuData {
    if IMU_ENABLED { SENSOR.lock().await.get_data().await } else { ImuData::default() }
}
/// The last reading of the task, in the axes of the chip.
pub fn imu_latest_raw() -> Option<ImuData> {
    LATEST.get()
}
/// The last reading of the task, in the axes of the remote and with the calibration of now.
pub fn imu_latest_data() -> Option<ImuData> {
    LATEST.get().map(|data| calibrate(data, &settings_get_imu()))
}
/// Applies the offsets, and turns the axes of the chip into those of the remote.
pub fn calibrate(mut data: ImuData, calibration: &ImuCalibrationSettings) -> ImuData {
    if !data.accel_valid {
        return data;
    }
    data.accel_x -= calibration.accel_x_offset;
    data.accel_y -= calibration.accel_y_offset;
    data.accel_z -= calibration.accel_z_offset;
    if calibration.swap_xy {
        swap(&mut data.accel_x, &mut data.accel_y);
        swap(&mut data.gyro_x, &mut data.gyro_y);
    }
    if calibration.invert_x {
        data.accel_x = -data.accel_x;
        data.gyro_x = -data.gyro_x;
    }
    if calibration.invert_y {
        data.accel_y = -data.accel_y;
        data.gyro_y = -data.gyro_y;
    }
    if calibration.invert_z {
        data.accel_z = -data.accel_z;
        data.gyro_z = -data.gyro_z;
    }
    data
}

static START: Signal<CriticalSectionRawMutex, ()> = Signal::new();
static STOP: Signal<CriticalSectionRawMutex, ()> = Signal::new();
static RETRY: Signal<CriticalSectionRawMutex, ()> = Signal::new();
static STOPPED: Signal<CriticalSectionRawMutex, ()> = Signal::new();
static RUNNING: AtomicBool = AtomicBool::new(false);

/// Permanent, on `System`. Reads the sensor every 50 ms from `imu_init` to `imu_deinit`.
pub async fn imu_task() {
    loop {
        START.wait().await;
        let mut gestures = Gestures::default();
        loop {
            sample(&mut gestures).await;
            match select3(delay_ticks(50), STOP.wait(), RETRY.wait()).await {
                Either3::First(()) => {}
                Either3::Second(()) => break,
                Either3::Third(()) => retry().await,
            }
        }
        logi!(TAG, "IMU task ended");
        STOPPED.signal(());
    }
}
/// Reads the sensor once and reports the gestures.
async fn sample(gestures: &mut Gestures) {
    let raw = imu_driver_get_raw_data().await;
    LATEST.set(Some(raw));
    let data = calibrate(raw, &settings_get_imu());
    if data.event == ImuEvent::DoubleTap {
        logi!(TAG, "Double tap event detected! Triggering callback.");
    }
    let now_ms = time::now_ms() as u64;
    for gesture in gestures.update(&data, now_ms) {
        if DEBUG_IMU && matches!(gesture, ImuGesture::Raised | ImuGesture::Lowered) {
            log_trace(now_ms, &data, gesture == ImuGesture::Raised);
        }
        trigger_gesture_callbacks(gesture);
    }
}
/// CSV at the detector's sample rate for replay; gyro is diagnostic only.
fn log_trace(now_ms: u64, data: &ImuData, raised: bool) {
    let ImuData { accel_x, accel_y, accel_z, gyro_x, gyro_y, gyro_z, .. } = data;
    logi!(
        TAG,
        "raise_trace,{now_ms},{accel_x:.4},{accel_y:.4},{accel_z:.4},{gyro_x:.3},{gyro_y:.3},{gyro_z:.3},{},{},{}",
        data.accel_valid as i32,
        data.gyro_valid as i32,
        raised as i32
    );
}
async fn retry() {
    const TAG: &CStr = c"PUBMOTE-IMU_CALIBRATION_SCREEN";
    if imu_driver_is_initialized() {
        return;
    }
    logi!(TAG, "IMU not initialized. Attempting re-initialization...");
    match imu_driver_init().await {
        Ok(()) => logi!(TAG, "Re-initialization succeeded"),
        Err(e) => loge!(TAG, "Re-initialization failed: {}", e.0),
    }
}
/// Lets the task start the sensor again if that failed before.
pub fn imu_retry_init() {
    if RUNNING.load(SeqCst) && !imu_driver_is_initialized() {
        RETRY.signal(());
    }
}

/// The task also runs without a working sensor, so that `imu_retry_init` can start it later.
pub async fn imu_init() {
    logi!(TAG, "imu_init called. IMU_ENABLED = {}", IMU_ENABLED as i32);
    if !IMU_ENABLED {
        return;
    }
    match imu_driver_init().await {
        Ok(()) => logi!(TAG, "imu_driver_init succeeded"),
        Err(e) => loge!(TAG, "imu_driver_init failed with error: {}", e.0),
    }
    RUNNING.store(true, SeqCst);
    START.signal(());
}
pub async fn imu_deinit() {
    if !IMU_ENABLED {
        return;
    }
    if RUNNING.swap(false, SeqCst) {
        STOP.signal(());
        STOPPED.wait().await;
    }
    ACTIVE.store(false, SeqCst);
    SENSOR.lock().await.deinit().await;
}
