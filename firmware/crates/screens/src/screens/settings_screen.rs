//! The Settings page, with a live preview of the display settings.
use crate::screens::ui_access::{global, on_ui, set_screen};
use crate::{
    display::{display_set_bl_level, display_set_rotation},
    ui::{
        color_utils::{hsv_to_rgb, rgb_to_hsv},
        device_preferences::ui_apply_theme,
        slint_window::get_slint_window,
    },
    ui_operation::ui_operation_start,
};
use alloc::{boxed::Box, vec::Vec};
use core::{
    ffi::CStr,
    sync::atomic::{AtomicU8, AtomicU32, Ordering::SeqCst},
};
use pm_core::haptic::HapticFeedbackPattern;
use pm_hal::{EspErr, exec};
use pm_services::{
    haptic::haptic_tap,
    led::{led_apply_mode, led_set_effect_solid},
    preferences::save_device_settings,
};
use pm_settings::{records::*, state::*, types::*};
use pm_ui::{
    ButtonActions, Screen, Theme, UiState,
    slint::{Color, ComponentHandle, ModelRc, SharedString},
};

const TAG: &CStr = c"PUBMOTE-SETTINGS_SCREEN";

fn build_options_model(options: SettingOptions) -> ModelRc<SharedString> {
    let labels: Vec<SharedString> = options.iter().map(|label| SharedString::from(*label)).collect();
    labels.as_slice().into()
}

/// A dropdown index only maps onto the enum while it is in range. Out of range
/// means the UI and the enum have drifted, so keep the stored value rather than
/// silently persisting whatever the index happens to land on.
fn choose<T: Copy>(index: i32, options: SettingOptions, from_raw: fn(i32) -> Option<T>, stored: &mut T) {
    if (0..options.len() as i32).contains(&index)
        && let Some(value) = from_raw(index)
    {
        *stored = value;
        return;
    }
    pm_hal::loge!(TAG, "Dropdown index {} out of range (count {}) - keeping stored value", index, options.len());
}

pub fn setup_settings_properties() {
    if get_slint_window().is_none() {
        return;
    }
    on_ui(|ui| {
        let preferences = settings_get_device();
        let state = ui.global::<UiState>();

        state.set_double_press_options(build_options_model(settings_double_press_options()));
        state.set_double_hold_options(build_options_model(settings_double_hold_options()));
        state.set_button_role_options(build_options_model(settings_button_role_options()));
        let [button2, button3] = pm_board::EXTRA_BUTTONS.map(|button| button.map_or("", |button| button.name));
        state.set_button2_name(button2.into());
        state.set_button3_name(button3.into());
        state.set_rotation_options(build_options_model(settings_rotation_options()));
        state.set_auto_off_options(build_options_model(settings_auto_off_options()));
        state.set_temp_units_options(build_options_model(settings_temp_units_options()));
        state.set_distance_units_options(build_options_model(settings_distance_units_options()));
        state.set_startup_sound_options(build_options_model(settings_startup_sound_options()));

        state.set_brightness(preferences.bl_level.into());
        state.set_double_press_index(preferences.double_press_action as i32);
        state.set_double_hold_index(preferences.double_hold_action as i32);
        let [button2, button3] = preferences.button_roles.map(|[press, double, hold, long]| ButtonActions {
            press: press as i32,
            double_press: double as i32,
            double_hold: hold as i32,
            long_press: long as i32,
        });
        state.set_button2_actions(button2);
        state.set_button3_actions(button3);
        state.set_rotation_index(preferences.screen_rotation as i32);
        state.set_auto_off_index(preferences.auto_off_time as i32);
        state.set_temp_units_index(preferences.temp_units as i32);
        state.set_distance_units_index(preferences.distance_units as i32);
        state.set_startup_sound_index(preferences.startup_sound as i32);
        state.set_haptics(preferences.haptics == Haptics::On);
        state.set_connection_alerts(preferences.connection_alerts == ConnectionAlerts::On);

        let hsv = rgb_to_hsv(preferences.theme_color);
        state.set_theme_h(hsv.h);
        state.set_theme_s(hsv.s);
        state.set_theme_l(hsv.v);
    });
}

fn chosen_haptics(state: &UiState) -> Haptics {
    if state.get_haptics() { Haptics::On } else { Haptics::Off }
}

/// Live preview while the user moves a slider, picks a rotation or switches the haptics.
pub fn handle_settings_changed() {
    let Some(ui) = get_slint_window() else { return };
    let state = ui.global::<UiState>();

    static LAST_BL: AtomicU8 = AtomicU8::new(255);
    let current_bl = state.get_brightness() as u8;
    if LAST_BL.swap(current_bl, SeqCst) != current_bl {
        display_set_bl_level(current_bl);
    }

    if let Some(rotation) = ScreenRotation::from_raw(state.get_rotation_index()) {
        display_set_rotation(rotation);
    }

    let haptics = chosen_haptics(&state);
    if settings_get_device().haptics != haptics {
        settings_set_haptics(haptics);
        haptic_tap(HapticFeedbackPattern::SingleClick); // Only felt after a change to On.
    }

    static LAST_RGB: AtomicU32 = AtomicU32::new(0xFFFF_FFFF);
    let rgb = hsv_to_rgb(state.get_theme_h(), state.get_theme_s(), state.get_theme_l());
    if LAST_RGB.load(SeqCst) != rgb {
        let theme = ui.global::<Theme>();
        let [_, r, g, b] = rgb.to_be_bytes();
        theme.set_accent(Color::from_rgb_u8(r, g, b));

        let luminance = 0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b);
        let text = if luminance > 140.0 { 0 } else { 255 };
        theme.set_primary_button_text(Color::from_rgb_u8(text, text, text));

        // Update the physical LED live.
        led_set_effect_solid(rgb);
        LAST_RGB.store(rgb, SeqCst);
    }
}

pub fn handle_settings_save() {
    pm_hal::logi!(TAG, "Save settings pressed");
    if get_slint_window().is_none() {
        return;
    }
    on_ui(|_| {
        // Read the modified settings back from Slint.
        let mut pending = settings_get_device();
        global(|state| {
            pending.bl_level = state.get_brightness() as u8;
            choose(
                state.get_double_press_index(),
                settings_double_press_options(),
                DoublePressAction::from_raw,
                &mut pending.double_press_action,
            );
            choose(
                state.get_double_hold_index(),
                settings_double_hold_options(),
                ButtonRole::from_raw,
                &mut pending.double_hold_action,
            );
            let actions = [state.get_button2_actions(), state.get_button3_actions()];
            for (actions, roles) in actions.into_iter().zip(&mut pending.button_roles) {
                let ButtonActions { press, double_press, double_hold, long_press } = actions;
                for (index, role) in [press, double_press, double_hold, long_press].into_iter().zip(roles) {
                    choose(index, settings_button_role_options(), ButtonRole::from_raw, role);
                }
            }
            choose(
                state.get_rotation_index(),
                settings_rotation_options(),
                ScreenRotation::from_raw,
                &mut pending.screen_rotation,
            );
            choose(
                state.get_auto_off_index(),
                settings_auto_off_options(),
                AutoOff::from_raw,
                &mut pending.auto_off_time,
            );
            choose(
                state.get_temp_units_index(),
                settings_temp_units_options(),
                TempUnits::from_raw,
                &mut pending.temp_units,
            );
            choose(
                state.get_distance_units_index(),
                settings_distance_units_options(),
                DistanceUnits::from_raw,
                &mut pending.distance_units,
            );
            choose(
                state.get_startup_sound_index(),
                settings_startup_sound_options(),
                StartupSound::from_raw,
                &mut pending.startup_sound,
            );
            pending.haptics = chosen_haptics(&state);
            pending.connection_alerts =
                if state.get_connection_alerts() { ConnectionAlerts::On } else { ConnectionAlerts::Off };
            pending.theme_color = hsv_to_rgb(state.get_theme_h(), state.get_theme_s(), state.get_theme_l());
        });

        ui_operation_start(
            "Saving settings...",
            Box::pin(exec::on_worker(move || {
                let fields = SETTINGS_DEVICE_BL_LEVEL
                    | SETTINGS_DEVICE_DOUBLE_PRESS_ACTION
                    | SETTINGS_DEVICE_BUTTON_ROLES
                    | SETTINGS_DEVICE_DOUBLE_HOLD_ACTION
                    | SETTINGS_DEVICE_SCREEN_ROTATION
                    | SETTINGS_DEVICE_AUTO_OFF_TIME
                    | SETTINGS_DEVICE_TEMP_UNITS
                    | SETTINGS_DEVICE_DISTANCE_UNITS
                    | SETTINGS_DEVICE_STARTUP_SOUND
                    | SETTINGS_DEVICE_HAPTICS
                    | SETTINGS_DEVICE_CONNECTION_ALERTS
                    | SETTINGS_DEVICE_THEME_COLOR;
                if !settings_update_device(&pending, fields) {
                    return Err(EspErr::INVALID_ARG);
                }
                save_device_settings()?;
                display_set_bl_level(settings_get_device().bl_level);
                led_apply_mode();
                Ok(())
            })),
            Some(Box::new(|| {
                display_set_rotation(settings_get_device().screen_rotation);
                ui_apply_theme();
                set_screen(Screen::Menu);
            })),
        );
    });
}
