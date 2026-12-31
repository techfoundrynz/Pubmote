//! The picture and interactive state of the pet. Every page that has room for it shows `UiState.pet-image`.
use crate::{
    screens::charge_screen::charge_screen_display_blanked,
    ui::{slint_window::get_slint_window, ui_local::ui_local},
    ui_operation::ui_processing_active,
};
use core::cell::RefCell;
use pm_control::{
    connection::{ConnectionState, connection_get_state},
    remoteinputs::remote_data,
    stats::stats_snapshot,
};
use pm_core::{pet_player::*, pets::*};
use pm_hal::time::now_ms;
use pm_settings::records::is_pocket_mode_enabled;
use pm_ui::{
    Navigation, Screen, UiState,
    slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer},
};

#[derive(Clone, Copy, PartialEq, Eq)]
struct ShownPose {
    stage: bool,
    offset_x: i8,
    brightness: u8,
    cue: PetCue,
}

struct Pet {
    /// `None` without a pet, or if it is hidden.
    installed: Option<PetPicture>,
    /// The pet that the gallery shows.
    gallery: Option<PetPicture>,
    player: PetPlayer,
    /// What `UiState.pet-image` shows, and until when.
    shown: Option<(Animation, usize)>,
    pose: Option<ShownPose>,
    /// Shutdown was selected in the Menu.
    shutdown_focused: bool,
    until: i64,
}
ui_local! {
    static PET: RefCell<Pet> = RefCell::new(Pet {
        installed: None,
        gallery: None,
        player: PetPlayer::new(),
        shown: None,
        pose: None,
        shutdown_focused: false,
        until: 0,
    });
}
fn pet_screen(screen: Screen) -> PetScreen {
    match screen {
        Screen::Stats => PetScreen::Stats,
        Screen::Charge => PetScreen::Charge,
        Screen::Menu => PetScreen::Menu,
        _ => PetScreen::Other,
    }
}
fn clear_pose(state: &UiState) {
    state.set_pet_stage(false);
    state.set_pet_offset_x(0.0);
    state.set_pet_brightness(1.0);
    state.set_pet_cue("".into());
    state.set_pet_cue_kind(0);
}
/// Changes something, and draws the pet again.
fn change(f: impl FnOnce(&mut Pet)) {
    PET.with(|pet| {
        let pet = &mut *pet.borrow_mut();
        f(pet);
        (pet.shown, pet.pose, pet.until) = (None, None, 0);
    });
    if let Some(window) = get_slint_window() {
        let state = window.global::<UiState>();
        state.set_pet_image(Image::default());
        clear_pose(&state);
    }
    pet_update();
}
pub fn pet_set_installed(picture: Option<PetPicture>) {
    change(|pet| pet.installed = picture);
}
pub fn pet_set_gallery(picture: Option<PetPicture>) {
    change(|pet| pet.gallery = picture);
}
fn send_event(event: PetEvent) {
    let now = now_ms();
    PET.with(|pet| {
        let pet = &mut *pet.borrow_mut();
        if pet.player.event(event, now) {
            pet.until = 0;
        }
    });
    pet_update();
}
pub fn handle_pet_tapped() {
    send_event(PetEvent::TapPet);
}
pub fn handle_pet_stage_tapped(target: i32) {
    send_event(PetEvent::TapStage(target.clamp(-100, 100) as i8));
}
pub fn pet_stat_tapped(side: i8) {
    send_event(PetEvent::StatTapped(side));
}
pub fn pet_picked_up() {
    send_event(PetEvent::PickedUp);
}
pub fn pet_screen_changed(screen: Screen) {
    send_event(PetEvent::ScreenEntered(pet_screen(screen)));
}

fn shutdown_focused(state: &UiState) -> bool {
    state.get_screen() == Screen::Menu && state.get_menu_focus_index() == 11
}
fn scene(state: &UiState) -> PetScene {
    let (stats, link) = (stats_snapshot(), connection_get_state());
    let screen = pet_screen(state.get_screen());
    let (stick_x, stick_y) = if screen == PetScreen::Stats && link == ConnectionState::Disconnected {
        let input = remote_data();
        (input.js_x, input.js_y)
    } else {
        (0.0, 0.0)
    };
    PetScene {
        link,
        speed: if stats.backwards { -stats.speed } else { stats.speed },
        warning: !state.get_board_state_message().is_empty(),
        board_low: link == ConnectionState::Connected && stats.battery_percentage <= PET_LOW_BATTERY,
        // No voltage: not measured yet.
        remote_low: stats.remote_battery_voltage > 0 && stats.remote_battery_percentage <= PET_LOW_BATTERY,
        charge: stats.charge_state,
        pocket_mode: is_pocket_mode_enabled(),
        screen,
        stick_x,
        stick_y,
        menu_shutdown_focused: shutdown_focused(state),
    }
}
fn apply_pose(state: &UiState, prev: &mut Option<ShownPose>, frame: Option<PetFrame>) {
    let next = frame.map_or(ShownPose { stage: false, offset_x: 0, brightness: 100, cue: PetCue::None }, |frame| {
        ShownPose { stage: frame.stage, offset_x: frame.offset_x, brightness: frame.brightness, cue: frame.cue }
    });
    if *prev == Some(next) {
        return;
    }
    *prev = Some(next);
    state.set_pet_stage(next.stage);
    state.set_pet_offset_x(f32::from(next.offset_x) / 100.0);
    state.set_pet_brightness(f32::from(next.brightness) / 100.0);
    state.set_pet_cue(next.cue.text().into());
    state.set_pet_cue_kind(next.cue.kind());
}
/// Shows the next frame when it is time. UI task only. A timer calls this, and the Stats page with new telemetry: then
/// both are drawn together.
pub fn pet_update() {
    let Some(window) = get_slint_window() else { return };
    let (state, now) = (window.global::<UiState>(), now_ms());
    // Below a dialog, or with the display off, it only costs power.
    if ui_processing_active() || window.global::<Navigation>().get_modal() || charge_screen_display_blanked() {
        return;
    }
    PET.with(|pet| {
        let pet = &mut *pet.borrow_mut();
        let chosen = Animation::ALL[state.get_pets_animation() as usize % Animation::ALL.len()];
        let screen = state.get_screen();
        let gallery = screen == Screen::Pets;
        // On Menu, keep top-of-list scrolling free by only animating when the pet is near the bottom viewport.
        let menu_pet_visible =
            screen == Screen::Menu && (state.get_scroll_offset_y() > 80 || state.get_menu_focus_index() >= 8);
        let shutdown_focused = shutdown_focused(&state);
        let focus_changed = shutdown_focused != pet.shutdown_focused;
        pet.shutdown_focused = shutdown_focused;
        if now < pet.until
            && !focus_changed
            && !(gallery && pet.shown.is_some_and(|(animation, _)| animation != chosen))
        {
            return;
        }
        let picture = if gallery && state.get_pets_page() > 0 { &pet.gallery } else { &pet.installed };
        let Some(picture) = picture else { return };
        let frame = match screen {
            Screen::Pets => {
                let column =
                    pet.shown.filter(|(animation, _)| *animation == chosen).map_or(0, |(_, column)| column + 1);
                Some(PetFrame {
                    animation: chosen,
                    column: column % chosen.frames(),
                    ms: CALM,
                    stage: false,
                    offset_x: 0,
                    brightness: 100,
                    cue: PetCue::None,
                })
            }
            Screen::Stats | Screen::Charge => pet.player.next_at(scene(&state), now),
            Screen::Menu if menu_pet_visible || pet.shown.is_none() => pet.player.next_at(scene(&state), now),
            // Stands ready for the next page.
            _ if pet.shown.is_none() => Some(PetFrame {
                animation: Animation::Idle,
                column: 0,
                ms: CALM,
                stage: false,
                offset_x: 0,
                brightness: 100,
                cue: PetCue::None,
            }),
            _ => return,
        };
        pet.until = now + frame.map_or(CALM, |frame| frame.ms);
        apply_pose(&state, &mut pet.pose, frame);
        let shown = frame.map(|frame| (frame.animation, frame.column));
        if shown == pet.shown {
            return;
        }
        pet.shown = shown;
        state.set_pet_image(shown.map_or_else(Image::default, |(animation, column)| {
            let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(PET_FRAME.0 as u32, PET_FRAME.1 as u32);
            for (pixel, [r, g, b, a]) in pixels.make_mut_slice().iter_mut().zip(picture.frame(animation, column)) {
                *pixel = Rgba8Pixel::new(r, g, b, a);
            }
            Image::from_rgba8_premultiplied(pixels)
        }));
    });
}
