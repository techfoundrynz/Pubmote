//! The Board lights page and its icon on the Stats page. The values come from the board, and nothing is saved here.
use crate::screens::ui_access::global;
use pm_control::lights::*;
use pm_core::protocol::{LightsChange, lights};
use pm_ui::UiState;

/// Shows what is known about the lights, on both pages.
pub fn show_board_lights(state: &UiState) {
    let view = lights_view();
    let message = match view {
        None => "No board connected",
        Some(board) if board.flags & lights::SET_UP == 0 => "No lights set up",
        Some(_) => "",
    };
    if state.get_board_lights_message() != message {
        state.set_board_lights_message(message.into());
    }
    let board = view.unwrap_or_default();
    let has = |flag| board.flags & flag != 0;
    state.set_lights_on(has(lights::ON));
    state.set_high_beam_on(has(lights::HIGH_BEAM));
    state.set_high_beam_supported(has(lights::HAS_HIGH_BEAM));
    state.set_status_bar_supported(has(lights::HAS_STATUS_BAR));
    state.set_refloat_brightness(has(lights::REFLOAT_BRIGHTNESS));
    if !state.get_brightness_held() {
        let max = board.max.clamp(1, 100);
        state.set_max_brightness(max.into());
        state.set_riding_brightness(board.riding.min(max).into());
        state.set_idle_brightness(board.idle.min(max).into());
        state.set_status_bar_brightness(board.status.min(max).into());
    }
}

pub fn handle_board_lights_refresh() {
    global(|state| show_board_lights(&state));
}

pub fn handle_toggle_board_lights() {
    let Some(board) = lights_view() else { return };
    lights_change(&LightsChange { mask: lights::ON, values: !board.flags & lights::ON, ..Default::default() });
    handle_board_lights_refresh();
}

pub fn handle_board_lights_changed(mask: i32) {
    global(|state| {
        let percent = |value: f32| (value + 0.5) as u8;
        lights_change(&LightsChange {
            mask: mask as u8,
            values: if state.get_high_beam_on() { lights::HIGH_BEAM } else { 0 },
            riding: percent(state.get_riding_brightness()),
            idle: percent(state.get_idle_brightness()),
            status: percent(state.get_status_bar_brightness()),
        });
    });
}
