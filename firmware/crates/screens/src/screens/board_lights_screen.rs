//! The Board lights page. The values come from the board, and nothing is saved here.
use crate::screens::ui_access::global;
use pm_control::{
    connection::{ConnectionState, connection_get_state},
    lights::*,
};
use pm_core::{
    control::lights::LightsView,
    protocol::{LightsChange, lights},
};

pub fn setup_board_lights_properties() {
    lights_set_open(true);
    update_board_lights();
}
pub fn teardown_board_lights_properties() {
    lights_set_open(false);
}

/// Runs every 100 ms while the page is open.
pub fn update_board_lights() {
    let view = lights_view();
    let message = match view {
        _ if connection_get_state() != ConnectionState::Connected => "No board connected",
        LightsView::Reading => "Reading...",
        LightsView::NoAnswer => "Update Float Accessories",
        LightsView::Known(board) if board.flags & lights::SET_UP == 0 => "No lights set up",
        LightsView::Known(_) => "",
    };
    global(|state| {
        state.set_board_lights_message(message.into());
        let LightsView::Known(board) = view else {
            state.set_brightness_held(false); // The sliders are gone.
            return;
        };
        let has = |flag| board.flags & flag != 0;
        state.set_board_lights_on(has(lights::ON));
        state.set_high_beam_on(has(lights::HIGH_BEAM));
        state.set_high_beam_supported(has(lights::HAS_HIGH_BEAM));
        state.set_refloat_brightness(has(lights::REFLOAT_BRIGHTNESS));
        if !state.get_brightness_held() {
            let max = board.max.clamp(1, 100);
            state.set_max_brightness(max.into());
            state.set_riding_brightness(board.riding.min(max).into());
            state.set_idle_brightness(board.idle.min(max).into());
        }
    });
}

pub fn handle_board_lights_changed(mask: i32) {
    global(|state| {
        let percent = |value: f32| (value + 0.5) as u8;
        let bit = |on, flag| if on { flag } else { 0 };
        lights_change(&LightsChange {
            mask: mask as u8,
            values: bit(state.get_board_lights_on(), lights::ON) | bit(state.get_high_beam_on(), lights::HIGH_BEAM),
            riding: percent(state.get_riding_brightness()),
            idle: percent(state.get_idle_brightness()),
        });
    });
}
