//! The Display and the Settings page, and those behind them. Each change applies at once and is saved quietly.
use crate::screens::ui_access::{global, set_screen};
use crate::{
    display::{display_set_bl_level, display_set_hbm, display_set_rotation, display_supports_hbm},
    ui::{
        color_utils::{hsv_to_rgb, rgb_to_hsv},
        device_preferences::ui_apply_theme,
        ui_local::ui_local,
    },
    ui_operation::{ui_save_quietly, ui_save_quietly_flush},
};
use alloc::vec::Vec;
use core::cell::Cell;
use pm_board::IMU_ENABLED;
use pm_core::haptic::HapticFeedbackPattern;
use pm_services::{
    haptic::haptic_tap,
    led::{led_apply_mode, led_is_supported, led_mode_label, led_set_effect_solid},
    preferences::save_device_settings,
};
use pm_settings::{dimming::hbm_mode_supported, records::*, state::*, types::*};
use pm_ui::{
    Screen, Setting,
    slint::{ModelRc, SharedString},
};

ui_local! {
    /// The setting whose list is open.
    static CHOICE: Cell<Setting> = Cell::new(Setting::Dimming);
}

pub(super) fn build_options_model(options: &[&str]) -> ModelRc<SharedString> {
    let labels: Vec<SharedString> = options.iter().map(|label| SharedString::from(*label)).collect();
    labels.as_slice().into()
}
fn hbm_modes() -> Vec<HbmMode> {
    let supported = |mode: &_| hbm_mode_supported(*mode, IMU_ENABLED, display_supports_hbm());
    HbmMode::ALL.iter().copied().filter(supported).collect()
}

/// UI task only.
pub fn setup_settings_properties() {
    global(|state| {
        let settings = settings_get_device();
        state.set_brightness(libm::roundf(f32::from(settings.bl_level) / 2.55));
        state.set_hbm_supported(display_supports_hbm());
        state.set_hbm_label(settings_hbm_options()[settings.hbm_mode as usize].into());
        state.set_dimming_mode_supported(IMU_ENABLED);
        state.set_dimming_mode_label(settings_dimming_options()[settings.dimming_mode as usize].into());
        state.set_led_mode_supported(led_is_supported());
        state.set_led_mode_label(led_mode_label(settings.led_mode).into());
        state.set_rotation_label(settings_rotation_options()[settings.screen_rotation as usize].into());
        state.set_distance_label(settings_distance_units_options()[settings.distance_units as usize].into());
        state.set_temperature_label(settings_temp_units_options()[settings.temp_units as usize].into());
        state.set_auto_off_label(settings_auto_off_options()[settings.auto_off_time as usize].into());
        state.set_startup_sound_label(settings_startup_sound_options()[settings.startup_sound as usize].into());
        state.set_connection_alerts(settings.connection_alerts == ConnectionAlerts::On);
        state.set_haptics(settings.haptics == Haptics::On);

        let hsv = rgb_to_hsv(settings.theme_color);
        state.set_theme_h(hsv.h);
        state.set_theme_s(hsv.s);
        state.set_theme_l(hsv.v);
    });
}
pub fn teardown_settings_properties() {
    ui_save_quietly_flush();
}
pub fn teardown_theme_color_properties() {
    led_apply_mode(); // The LED has shown the color, whatever its mode.
    ui_save_quietly_flush();
}

pub fn handle_brightness_edited() {
    let Some(percent) = global(|state| state.get_brightness()) else { return };
    let level = libm::roundf(percent * 2.55) as u8;
    if level != settings_get_device().bl_level {
        settings_set_bl_level(level);
        display_set_bl_level(level);
        if settings_get_device().hbm_mode == HbmMode::Always {
            // Otherwise the slider would change nothing.
            settings_set_hbm_mode(HbmMode::Off);
            display_set_hbm(false);
            setup_settings_properties();
        }
        ui_save_quietly(save_device_settings);
    }
}
pub fn handle_theme_color_edited() {
    let color = global(|state| hsv_to_rgb(state.get_theme_h(), state.get_theme_s(), state.get_theme_l()));
    if let Some(rgb) = color.filter(|rgb| *rgb != settings_get_device().theme_color) {
        settings_set_theme_color(rgb);
        ui_apply_theme();
        led_set_effect_solid(rgb);
        ui_save_quietly(save_device_settings);
    }
}

fn next<T: Copy>(values: &[T], present: usize) -> T {
    values[(present + 1) % values.len()]
}
pub fn handle_change_setting(setting: Setting) {
    let settings = settings_get_device();
    match setting {
        Setting::Dimming => {
            return open_list(setting, "DIMMING", settings_dimming_options(), settings.dimming_mode as usize);
        }
        Setting::Hbm => {
            let modes = hbm_modes();
            let labels: Vec<&str> = modes.iter().map(|mode| settings_hbm_options()[*mode as usize]).collect();
            let present = modes.iter().position(|mode| *mode == settings.hbm_mode);
            return open_list(setting, "HBM MODE", &labels, present.unwrap_or(0));
        }
        Setting::Rotation => {
            return open_list(setting, "ROTATION", settings_rotation_options(), settings.screen_rotation as usize);
        }
        Setting::AutoOff => {
            return open_list(setting, "AUTO-OFF", settings_auto_off_options(), settings.auto_off_time as usize);
        }
        Setting::LedMode => {
            settings_set_led_mode(next(LedMode::ALL, settings.led_mode as usize));
            led_apply_mode();
        }
        Setting::Distance => {
            settings_set_distance_units(next(DistanceUnits::ALL, settings.distance_units as usize));
        }
        Setting::Temperature => {
            settings_set_temp_units(next(TempUnits::ALL, settings.temp_units as usize));
        }
        Setting::StartupSound => {
            settings_set_startup_sound(next(StartupSound::ALL, settings.startup_sound as usize));
        }
        Setting::ConnectionAlerts => {
            settings_set_connection_alerts(next(ConnectionAlerts::ALL, settings.connection_alerts as usize));
        }
        Setting::Haptics => {
            settings_set_haptics(next(Haptics::ALL, settings.haptics as usize));
            haptic_tap(HapticFeedbackPattern::SingleClick); // Only felt after a change to On.
        }
    }
    setup_settings_properties();
    ui_save_quietly(save_device_settings);
}

fn open_list(setting: Setting, title: &str, options: &[&str], present: usize) {
    CHOICE.with(|choice| choice.set(setting));
    global(|state| {
        state.set_choice_title(title.into());
        state.set_choice_options(build_options_model(options));
        state.set_choice(present as i32);
        state.set_choice_return(state.get_screen());
        state.set_screen(Screen::Choice);
    });
}
pub fn handle_choose(index: i32) {
    match CHOICE.with(Cell::get) {
        Setting::Dimming => {
            if let Some(mode) = DimmingMode::from_raw(index) {
                settings_set_dimming_mode(mode);
            }
        }
        Setting::Hbm => {
            if let Some(mode) = hbm_modes().get(index as usize) {
                settings_set_hbm_mode(*mode);
                display_set_hbm(*mode == HbmMode::Always);
            }
        }
        Setting::Rotation => {
            if let Some(rotation) = ScreenRotation::from_raw(index) {
                settings_set_screen_rotation(rotation);
                display_set_rotation(rotation);
            }
        }
        _ => {
            if let Some(time) = AutoOff::from_raw(index) {
                settings_set_auto_off_time(time);
            }
        }
    }
    setup_settings_properties();
    ui_save_quietly(save_device_settings);
    if let Some(screen) = global(|state| state.get_choice_return()) {
        set_screen(screen);
    }
}
