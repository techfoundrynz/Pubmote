//! The Motion page: where level is, and the directions of the motion sensor.
use crate::screens::ui_access::{ask, global, set_screen};
use crate::{
    ui::{screen_status::is_motion_screen_active, ui_local::ui_local},
    ui_operation::{ui_operation_start, ui_save_quietly, ui_save_quietly_flush},
};
use alloc::{boxed::Box, format};
use core::{
    cell::{Cell, RefCell},
    ffi::CStr,
    time::Duration,
};
use pm_board::{IMU_ENABLED, IMU_INVERT_X, IMU_INVERT_Y, IMU_INVERT_Z, IMU_SWAP_XY};
use pm_core::imu::level::{LevelFinder, Pose, tilt_degrees};
use pm_hal::{exec, logi};
use pm_services::imu::{calibrate, imu_driver_is_initialized, imu_latest_raw, imu_retry_init};
use pm_settings::{
    records::save_imu_calibration,
    state::{settings_get_device, settings_get_imu, settings_set_imu},
    types::{ImuCalibrationSettings, ScreenRotation},
};
use pm_ui::{
    Screen,
    slint::{Timer, TimerMode},
};

const TAG: &CStr = c"PUBMOTE-IMU_CALIBRATION_SCREEN";
const UPDATE_INTERVAL: Duration = Duration::from_millis(50);

ui_local! {
    static FINDER: RefCell<Option<LevelFinder>> = const { RefCell::new(None) };
    /// The new level, until it is saved.
    static DRAFT: Cell<Option<ImuCalibrationSettings>> = const { Cell::new(None) };
    static UPDATE_TIMER: Timer = Timer::default();
}

/// Runs every 50 ms while one of the pages is open, on the readings of the IMU task.
fn update() {
    if !is_motion_screen_active() {
        logi!(TAG, "IMU calibration task ended");
        UPDATE_TIMER.with(|timer| timer.stop());
        return;
    }
    // The sensor may have started since the last time.
    global(|state| state.set_motion_works(imu_driver_is_initialized()));
    let Some(raw) = imu_latest_raw().filter(|data| data.accel_valid) else { return };
    let pose = FINDER.with(|finder| {
        finder.borrow_mut().as_mut().map(|finder| {
            let pose = finder.sample([raw.accel_x, raw.accel_y, raw.accel_z]);
            // A short movement, as by a press, does not count.
            if pose == Pose::Moving && finder.offsets().is_some() { Pose::Flat } else { pose }
        })
    });
    // Before the new level is set, the bubble shows what counts as flat, without the old level.
    let level = DRAFT.with(|d| d.get()).unwrap_or_else(|| without_level(settings_get_imu()));
    let data = calibrate(raw, &level);
    let (x, y, z) = (data.accel_x, data.accel_y, data.accel_z);
    let (shown_x, shown_y) = on_screen(x, y, settings_get_device().screen_rotation);
    global(|state| {
        state.set_motion_pose(pose.unwrap_or(Pose::Moving) as i32);
        state.set_motion_x(shown_x);
        state.set_motion_y(shown_y);
        state.set_motion_tilt(tilt_degrees([x, y, z]) as i32);
        // Adding 0 makes 0 of -0.
        let text = |[x, y, z]: [f32; 3], scale: f32| {
            let [x, y, z] = [x, y, z].map(|v| libm::roundf(v * scale) / scale + 0.0);
            (x, y, z)
        };
        let data = calibrate(raw, &settings_get_imu());
        let (x, y, z) = text([data.accel_x, data.accel_y, data.accel_z], 100.0);
        state.set_motion_accel(format!("{x:6.2}{y:6.2}{z:6.2}").as_str().into());
        let (x, y, z) = text([data.gyro_x, data.gyro_y, data.gyro_z], 1.0);
        state.set_motion_gyro(format!("{x:6.0}{y:6.0}{z:6.0}").as_str().into());
    });
}
fn without_level(c: ImuCalibrationSettings) -> ImuCalibrationSettings {
    ImuCalibrationSettings { accel_x_offset: 0.0, accel_y_offset: 0.0, accel_z_offset: 0.0, ..c }
}
/// From the directions of the remote to those of the picture, which the user can turn.
fn on_screen(x: f32, y: f32, rotation: ScreenRotation) -> (f32, f32) {
    match rotation as i32 {
        1 => (-y, x),
        2 => (-x, -y),
        3 => (y, -x),
        _ => (x, y),
    }
}

fn show_directions() {
    let c = settings_get_imu();
    global(|state| {
        state.set_motion_invert_x(c.invert_x);
        state.set_motion_invert_y(c.invert_y);
        state.set_motion_swap(c.swap_xy);
    });
}
fn show_draft(draft: Option<ImuCalibrationSettings>) {
    DRAFT.with(|d| d.set(draft));
    global(|state| state.set_motion_set(draft.is_some()));
}
pub fn setup_motion_properties() {
    FINDER.with(|finder| *finder.borrow_mut() = Some(LevelFinder::new(IMU_INVERT_Z)));
    show_draft(None);
    show_directions();
    global(|state| state.set_motion_pose(Pose::Moving as i32));
    imu_retry_init();
    if IMU_ENABLED {
        update();
        UPDATE_TIMER.with(|timer| timer.start(TimerMode::Repeated, UPDATE_INTERVAL, update));
    }
}
pub fn handle_motion_primary() {
    if !imu_driver_is_initialized() {
        imu_retry_init();
        return;
    }
    if let Some(draft) = DRAFT.with(|d| d.get()) {
        settings_set_imu(&draft);
        let work = Box::pin(async { exec::on_worker(save_imu_calibration).await });
        ui_operation_start("Saving level...", work, Some(Box::new(|| set_screen(Screen::Settings))));
        return;
    }
    let Some([x, y, z]) = FINDER.with(|finder| finder.borrow().as_ref().and_then(|finder| finder.offsets())) else {
        return;
    };
    let level =
        ImuCalibrationSettings { accel_x_offset: x, accel_y_offset: y, accel_z_offset: z, ..settings_get_imu() };
    show_draft(Some(ImuCalibrationSettings { invert_z: IMU_INVERT_Z, ..level }));
}
/// Goes back to the start, or leaves the page.
pub fn handle_motion_back() {
    if DRAFT.with(|d| d.get()).is_some() {
        show_draft(None);
    } else {
        set_screen(Screen::Settings);
    }
}
/// 0: inverts X, 1: inverts Y, 2: swaps them, 3: everything as on a new remote, after a question
pub fn handle_motion_change(what: i32) {
    let mut c = settings_get_imu();
    match what {
        0 => c.invert_x = !c.invert_x,
        1 => c.invert_y = !c.invert_y,
        2 => c.swap_xy = !c.swap_xy,
        _ => {
            return ask(
                "Reset motion sensor?",
                "The level and the directions become as on a new remote.",
                "Reset",
                || {
                    change(ImuCalibrationSettings {
                        accel_x_offset: 0.0,
                        accel_y_offset: 0.0,
                        accel_z_offset: 0.0,
                        invert_x: IMU_INVERT_X,
                        invert_y: IMU_INVERT_Y,
                        invert_z: IMU_INVERT_Z,
                        swap_xy: IMU_SWAP_XY,
                    });
                },
            );
        }
    }
    change(c);
}
fn change(c: ImuCalibrationSettings) {
    settings_set_imu(&c);
    show_directions();
    ui_save_quietly(save_imu_calibration);
}
pub fn teardown_motion_properties() {
    ui_save_quietly_flush();
}
