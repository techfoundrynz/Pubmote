use crate::imu::{
    imu_datatypes::{ImuData, ImuEvent},
    imu_driver::{imu_driver_deinit, imu_driver_get_data, imu_driver_init},
    movement_detector::MovementDetector,
    raise_detector::RaiseDetector,
};
use core::{
    ffi::CStr,
    ptr::fn_addr_eq,
    sync::atomic::{AtomicBool, Ordering::SeqCst},
};
use pm_board::IMU_ENABLED;
use pm_hal::{
    EspErr, EspResult, loge, logi,
    sync::{Critical, Mutex},
    task::{PsramStack, TaskConfig, TaskHandle, delay_ms},
    time,
};

const TAG: &CStr = c"PUBREMOTE-IMU";
/// Logs every sample as CSV for `raise_trace_replay` (`-D DEBUG_IMU` in C++).
const DEBUG_IMU: bool = false;

c_enum! { pub enum ImuGesture { Lowered = 0, Raised = 1, DoubleTap = 2, Moved = 3, } }
pub type ImuGestureCb = fn(ImuGesture);

const MAX_IMU_CALLBACKS: usize = 4;
static GESTURE_CALLBACKS: Critical<[Option<ImuGestureCb>; MAX_IMU_CALLBACKS]> = Critical::new([None; MAX_IMU_CALLBACKS]);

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

/// The detectors behind the gestures.
#[derive(Default)]
pub struct Gestures {
    raise: RaiseDetector,
    movement: MovementDetector,
}
impl Gestures {
    /// Calls `trigger` for every gesture of one sample: a tap, then a movement, then always the pose.
    pub fn update(&mut self, data: &ImuData, now_ms: u64, mut trigger: impl FnMut(ImuGesture)) {
        if data.event == ImuEvent::DoubleTap {
            logi!(TAG, "Double tap event detected! Triggering callback.");
            trigger(ImuGesture::DoubleTap);
        }
        let (x, y, z) = (data.accel_x, data.accel_y, data.accel_z);
        if self.movement.update(now_ms, x, y, z, data.accel_valid) {
            trigger(ImuGesture::Moved);
        }
        let raised = self.raise.update(now_ms, x, y, z, data.accel_valid);
        if DEBUG_IMU {
            // CSV at the detector's sample rate for replay; gyro is diagnostic only.
            logi!(
                TAG,
                "raise_trace,{},{:.4},{:.4},{:.4},{:.3},{:.3},{:.3},{},{},{}",
                now_ms,
                x,
                y,
                z,
                data.gyro_x,
                data.gyro_y,
                data.gyro_z,
                data.accel_valid as i32,
                data.gyro_valid as i32,
                raised as i32
            );
        }
        trigger(if raised { ImuGesture::Raised } else { ImuGesture::Lowered });
    }
}

static IMU_TASK: Mutex<Option<TaskHandle>> = Mutex::new(None);
static IMU_SHOULD_RUN: AtomicBool = AtomicBool::new(false);
static IMU_RUNNING: AtomicBool = AtomicBool::new(false);
static IMU_TASK_STACK: PsramStack = PsramStack::new();

fn imu_task() {
    IMU_RUNNING.store(true, SeqCst);
    let mut gestures = Gestures::default();
    while IMU_SHOULD_RUN.load(SeqCst) {
        let data = imu_driver_get_data();
        gestures.update(&data, time::now_ms() as u64, trigger_gesture_callbacks);
        delay_ms(50);
    }
    logi!(TAG, "IMU task ended");
    IMU_RUNNING.store(false, SeqCst);
}

pub fn imu_init() {
    logi!(TAG, "imu_init called. IMU_ENABLED = {}", IMU_ENABLED as i32);
    if !IMU_ENABLED {
        return;
    }
    match imu_driver_init() {
        Ok(()) => logi!(TAG, "imu_driver_init succeeded"),
        Err(err) => loge!(TAG, "imu_driver_init failed with error: {}", err.0),
    }
    IMU_SHOULD_RUN.store(true, SeqCst);
    let config = TaskConfig { name: c"imu_task", stack: 4096, priority: 2, core: None };
    *IMU_TASK.lock() = IMU_TASK_STACK.spawn(config, imu_task).ok();
}

pub fn imu_deinit() {
    if !IMU_ENABLED {
        return;
    }
    let mut task = IMU_TASK.lock();
    if task.is_some() {
        // Ask it to exit and wait. The task spends its life in I2C transfers, so it must never be
        // stopped in the middle of one: the bus lock would stay taken for good.
        IMU_SHOULD_RUN.store(false, SeqCst);
        for _ in 0..100 {
            if !IMU_RUNNING.load(SeqCst) {
                break;
            }
            delay_ms(10);
        }
        if IMU_RUNNING.load(SeqCst) {
            loge!(TAG, "IMU task did not exit - leaving it");
        }
        *task = None;
    }
    let _ = imu_driver_deinit();
}
