use crate::screens::ui_access::{global, on_ui, open_screen, set_screen};
use crate::{
    ui::{screen_status::is_imu_calibration_screen_active, slint_window::get_slint_window, ui_local::ui_local},
    ui_operation::ui_operation_start,
};
use alloc::{boxed::Box, format};
use core::{cell::Cell, ffi::CStr, time::Duration};
use pm_board::IMU_ENABLED;
use pm_core::imu::types::{ImuData, ImuEvent};
use pm_hal::{EspErr, exec, logi, logw, sync::Critical};
use pm_services::imu::{imu_driver_get_raw_data, imu_driver_is_initialized, imu_latest_data, imu_retry_init};
use pm_settings::{
    records::save_imu_calibration,
    state::{settings_get_imu, settings_set_imu},
    types::ImuCalibrationSettings,
};
use pm_ui::{
    Screen, UiState,
    slint::{ComponentHandle, Timer, TimerMode},
};

const TAG: &CStr = c"PUBREMOTE-IMU_CALIBRATION_SCREEN";
const UPDATE_INTERVAL: Duration = Duration::from_millis(50);
/// One line each second.
const UPDATES_PER_LOG: u32 = 20;

ui_local! {
    /// Comes back with "Cancel".
    static ORIGINAL: Cell<Option<ImuCalibrationSettings>> = const { Cell::new(None) };
    static STEP: Cell<i32> = const { Cell::new(1) };
    static UPDATE_TIMER: Timer = Timer::default();
    static UPDATES: Cell<u32> = const { Cell::new(0) };
}

fn show_step(step: i32) {
    STEP.with(|s| s.set(step));
    let (text, button) = match step {
        1 => ("Verify the bubble level moves. Tap Next to begin calibration.", "Next"),
        2 => ("Place the remote on a flat, level surface and tap Calibrate.", "Calibrate"),
        3 => ("Verify direction. Use Inv X/Y and Swap XY buttons below if needed.", "Next"),
        _ => ("Confirm the bubble level tilts correctly. Tap Save to apply.", "Save"),
    };
    global(|state| {
        state.set_imu_calibration_step_text(text.into());
        state.set_imu_calibration_primary_button_text(button.into());
        state.set_imu_calibration_show_axis_controls(step == 3);
    });
}
fn event_to_string(event: ImuEvent) -> &'static str {
    match event {
        ImuEvent::None => "None",
        ImuEvent::WomMotion => "Motion",
        ImuEvent::Tap => "Tap",
        ImuEvent::OrientationChange => "Orientation Change",
        ImuEvent::DoubleTap => "Unknown", // No page names it.
    }
}

/// Shows the current pose and gesture. Runs every 50 ms while the page is open, on the readings of the IMU task.
fn update_readout() {
    if !is_imu_calibration_screen_active() {
        logi!(TAG, "IMU calibration task ended");
        UPDATE_TIMER.with(|timer| timer.stop());
        return;
    }
    // The sensor may have started since the last time.
    global(|state| state.set_imu_calibration_enabled(imu_driver_is_initialized()));
    let Some(data) = imu_latest_data().filter(|data| data.accel_valid) else { return };
    let ImuData { accel_x: ax, accel_y: ay, accel_z: az, gyro_x: gx, gyro_y: gy, gyro_z: gz, .. } = data;

    // Use calibrated/inverted Z directly to evaluate viewing tilt angle and orientation status
    let face_status = match az {
        z if z > 0.70 => "Face Up",
        z if z < -0.70 => "Face Down",
        _ => "Tilted",
    };
    let updates = UPDATES.with(|u| u.replace((u.get() + 1) % UPDATES_PER_LOG)) + 1;
    if updates == UPDATES_PER_LOG {
        logi!(
            TAG,
            "Live IMU - Accel: [{ax:.2}, {ay:.2}, {az:.2}], Gyro: [{gx:.1}, {gy:.1}, {gz:.1}], Orient: {face_status}, Event: {}",
            event_to_string(data.event)
        );
    }
    global(|state| {
        state.set_imu_calibration_accel_x(ax);
        state.set_imu_calibration_accel_y(ay);
        state.set_imu_calibration_accel_z(az);
        state.set_imu_calibration_gyro_x(gx);
        state.set_imu_calibration_gyro_y(gy);
        state.set_imu_calibration_gyro_z(gz);
        state.set_imu_calibration_accel_text(format!("A: X={ax:.2} Y={ay:.2} Z={az:.2}").as_str().into());
        state.set_imu_calibration_gyro_text(format!("G: X={gx:.1} Y={gy:.1} Z={gz:.1}").as_str().into());
        state.set_imu_calibration_event_text(format!("Orient: {face_status} (Z={az:.2})").as_str().into());
    });
}

/// Changes the preview, which is not saved, and returns it.
fn preview(change: impl FnOnce(&mut ImuCalibrationSettings)) -> ImuCalibrationSettings {
    let mut calibration = settings_get_imu();
    change(&mut calibration);
    settings_set_imu(&calibration);
    settings_get_imu()
}
fn connect_axis_controls(state: &UiState) {
    state.on_imu_calibration_calibrate_level(|| calibrate_level(false));
    state.on_imu_calibration_toggle_invert_x(|| {
        let on = preview(|c| c.invert_x = !c.invert_x).invert_x;
        logi!(TAG, "Invert X toggled (in-memory): {}", on as i32);
        on_ui(move |ui| ui.global::<UiState>().set_imu_calibration_invert_x(on));
    });
    state.on_imu_calibration_toggle_invert_y(|| {
        let on = preview(|c| c.invert_y = !c.invert_y).invert_y;
        logi!(TAG, "Invert Y toggled (in-memory): {}", on as i32);
        on_ui(move |ui| ui.global::<UiState>().set_imu_calibration_invert_y(on));
    });
    state.on_imu_calibration_toggle_swap_xy(|| {
        let on = preview(|c| c.swap_xy = !c.swap_xy).swap_xy;
        logi!(TAG, "Swap X/Y toggled (in-memory): {}", on as i32);
        on_ui(move |ui| ui.global::<UiState>().set_imu_calibration_swap_xy(on));
    });
}

pub fn setup_imu_calibration_properties() {
    logi!(TAG, "setup_imu_calibration_properties called. IMU_ENABLED = {}", IMU_ENABLED as i32);
    if get_slint_window().is_none() {
        return;
    }
    let calibration = settings_get_imu();
    ORIGINAL.with(|o| o.set(Some(calibration)));
    show_step(1);
    imu_retry_init();
    global(|state| {
        state.set_imu_calibration_enabled(IMU_ENABLED && imu_driver_is_initialized());
        state.set_imu_calibration_invert_x(calibration.invert_x);
        state.set_imu_calibration_invert_y(calibration.invert_y);
        state.set_imu_calibration_swap_xy(calibration.swap_xy);
        connect_axis_controls(&state);
    });
    if IMU_ENABLED {
        UPDATES.with(|u| u.set(0));
        logi!(TAG, "IMU screen task started");
        update_readout();
        UPDATE_TIMER.with(|timer| timer.start(TimerMode::Repeated, UPDATE_INTERVAL, update_readout));
    } else {
        logw!(TAG, "IMU is disabled at compile time via IMU_ENABLED");
    }
}
pub fn handle_open_imu_calibration() {
    logi!(TAG, "Open IMU calibration pressed");
    open_screen(Screen::ImuCalibration);
}
pub fn handle_imu_calibration_back() {
    logi!(TAG, "IMU back/cancel pressed. Restoring original calibration settings...");
    if let Some(original) = ORIGINAL.with(|o| o.get()) {
        settings_set_imu(&original);
    }
    open_screen(Screen::Menu);
}
pub fn handle_imu_calibration_primary() {
    let step = STEP.with(|s| s.get());
    logi!(TAG, "IMU calibration primary action at step {}", step);
    match step {
        1 => show_step(2),
        2 => calibrate_level(true),
        3 => show_step(4),
        4 => {
            logi!(TAG, "IMU Calibration completed. Saving to NVS...");
            let work = Box::pin(async { exec::on_worker(save_imu_calibration).await });
            ui_operation_start("Saving calibration...", work, Some(Box::new(|| set_screen(Screen::Menu))));
        }
        _ => {}
    }
}
/// Takes the present position as level.
fn calibrate_level(advance: bool) {
    /// From the radio session task to the UI. Only one operation runs at a time.
    static READING: Critical<Option<ImuData>> = Critical::new(None);
    let work = async move {
        if !imu_driver_is_initialized() {
            return Err(EspErr::INVALID_STATE);
        }
        let raw = imu_driver_get_raw_data().await;
        READING.set(Some(raw));
        if raw.accel_valid { Ok(()) } else { Err(EspErr::FAIL) }
    };
    let completed = move || {
        let data = READING.get().unwrap_or_default();
        preview(|c| {
            c.accel_x_offset = data.accel_x;
            c.accel_y_offset = data.accel_y;
            c.invert_z = data.accel_z < 0.0;
            c.accel_z_offset = data.accel_z + if c.invert_z { 1.0 } else { -1.0 };
        });
        if advance {
            show_step(3);
        }
    };
    ui_operation_start("Calibrating level...", Box::pin(work), Some(Box::new(completed)));
}
