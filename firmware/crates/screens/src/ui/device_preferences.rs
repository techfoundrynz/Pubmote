use crate::ui::slint_window::{get_slint_window, ui_window_exists};
use crate::{
    display::{
        display_get_hbm, display_set_bl_level, display_set_hbm, display_set_rotation,
        event_loop::{invoke_from_event_loop, rotated_size},
    },
    screens::{
        charge_screen::charge_screen_display_blanked, settings_screen::setup_settings_properties,
        stats_screen::stats_screen_refresh_brightness,
    },
};
use pm_board::UI_SHAPE;
use pm_control::{
    remoteinputs::{input_pins_button_enabled, input_pins_x_enabled, input_pins_y_enabled},
    stats::stats_update,
};
use pm_services::led::{led_apply_mode, led_mode_label};
use pm_settings::{
    records::is_pocket_mode_enabled,
    state::settings_get_device,
    types::{DeviceSettings, DimmingMode},
};
use pm_ui::{
    AppWindow, Screen, Theme, UiState,
    slint::{Color, ComponentHandle, platform::software_renderer::RenderingRotation},
};

pub fn ui_dimming_mode_label(mode: DimmingMode) -> &'static str {
    match mode {
        DimmingMode::Off => "Off",
        DimmingMode::Dim => "50%",
        DimmingMode::ScreenOff => "Screen off",
        DimmingMode::Hbm => "HBM raised",
        DimmingMode::HbmAlways => "HBM always",
    }
}
/// Any task: the inputs may be on other pins, or gone.
pub fn ui_refresh_input_support() {
    if !ui_window_exists() {
        // UI not up yet - connect_callbacks() picks the values up on init
        return;
    }
    let x_supported = input_pins_x_enabled();
    let y_supported = input_pins_y_enabled();
    let button_supported = input_pins_button_enabled();
    invoke_from_event_loop(move || {
        let Some(window) = get_slint_window() else { return };
        let state = window.global::<UiState>();
        state.set_joystick_supported(x_supported || y_supported);
        state.set_joystick_x_supported(x_supported);
        state.set_joystick_y_supported(y_supported);
        state.set_button_supported(button_supported);
    });
}
/// Resolution and shape of this board's panel, as the user sees it with this rotation.
pub(crate) fn apply_panel_geometry(window: &AppWindow, rotation: RenderingRotation) {
    let theme = window.global::<Theme>();
    let (width, height) = rotated_size(rotation);
    theme.set_panel_res(width.min(height) as f32);
    theme.set_panel_width(width as f32);
    theme.set_panel_height(height as f32);
    // false = circular, true = square/rectangular
    theme.set_is_square_mode(UI_SHAPE == 1);
}
pub fn ui_apply_theme() {
    let Some(window) = get_slint_window() else { return };
    let theme = window.global::<Theme>();
    let [_, r, g, b] = settings_get_device().theme_color.to_be_bytes();
    theme.set_accent(Color::from_rgb_u8(r, g, b));
    let luminance = 0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32;
    let text = if luminance > 140.0 { 0 } else { 255 };
    theme.set_primary_button_text(Color::from_rgb_u8(text, text, text));
    theme.set_bg(Color::from_rgb_u8(0, 0, 0));
    theme.set_text(Color::from_rgb_u8(255, 255, 255));
    theme.set_text_dim(Color::from_rgb_u8(154, 154, 154));
}
/// Any task: applies preferences that were changed outside the settings screen.
pub fn ui_refresh_device_settings(previous: &DeviceSettings) {
    if !ui_window_exists() {
        return;
    }
    let old = *previous;
    setup_settings_properties();
    invoke_from_event_loop(move || {
        let Some(window) = get_slint_window() else { return };
        let state = window.global::<UiState>();
        let preferences = settings_get_device();
        let blanked = state.get_screen() == Screen::Charge && charge_screen_display_blanked();
        if state.get_screen() == Screen::Stats {
            stats_screen_refresh_brightness();
        } else {
            display_set_bl_level(if blanked { 0 } else { preferences.bl_level });
        }
        if old.screen_rotation != preferences.screen_rotation {
            display_set_rotation(preferences.screen_rotation);
        }
        if state.get_screen() != Screen::Stats {
            let hbm = !blanked && preferences.dimming_mode == DimmingMode::HbmAlways;
            if display_get_hbm() != hbm {
                display_set_hbm(hbm);
            }
        }
        ui_apply_theme();
        led_apply_mode();
        state.set_pocket_mode_active(is_pocket_mode_enabled());
        state.set_dimming_mode_label(ui_dimming_mode_label(preferences.dimming_mode).into());
        state.set_led_mode_label(led_mode_label(preferences.led_mode).into());
        stats_update();
    });
}
