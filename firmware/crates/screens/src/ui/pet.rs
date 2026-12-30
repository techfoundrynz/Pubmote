//! The picture of the pet. Every page that has room for it shows the same `UiState.pet-image`.
use crate::{
    screens::charge_screen::charge_screen_display_blanked,
    ui::{slint_window::get_slint_window, ui_local::ui_local},
    ui_operation::ui_processing_active,
};
use core::cell::RefCell;
use pm_control::{
    connection::{ConnectionState, connection_get_state},
    stats::stats_snapshot,
};
use pm_core::{pet_player::*, pets::*};
use pm_hal::time::now_ms;
use pm_settings::records::is_pocket_mode_enabled;
use pm_ui::{
    Navigation, Screen, UiState,
    slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer},
};

struct Pet {
    /// `None` without a pet, or if it is hidden.
    installed: Option<PetPicture>,
    /// The pet that the gallery shows.
    gallery: Option<PetPicture>,
    player: PetPlayer,
    /// What `UiState.pet-image` shows, and until when.
    shown: Option<(Animation, usize)>,
    until: i64,
}
ui_local! {
    static PET: RefCell<Pet> = RefCell::new(Pet {
        installed: None,
        gallery: None,
        player: PetPlayer::new(),
        shown: None,
        until: 0,
    });
}
/// Changes something, and draws the pet again.
fn change(f: impl FnOnce(&mut Pet)) {
    PET.with(|pet| {
        let pet = &mut *pet.borrow_mut();
        f(pet);
        (pet.shown, pet.until) = (None, 0);
    });
    if let Some(window) = get_slint_window() {
        window.global::<UiState>().set_pet_image(Image::default());
    }
    pet_update();
}
pub fn pet_set_installed(picture: Option<PetPicture>) {
    change(|pet| pet.installed = picture);
}
pub fn pet_set_gallery(picture: Option<PetPicture>) {
    change(|pet| pet.gallery = picture);
}
/// The file of the pet in the gallery, if there is memory for a copy.
pub fn pet_copy_gallery() -> Option<PetPicture> {
    PET.with(|pet| {
        let (pet, mut copy) = (pet.borrow(), alloc::vec::Vec::new());
        copy.try_reserve_exact(PET_BYTES).ok()?;
        copy.extend_from_slice(pet.gallery.as_ref()?.bytes());
        PetPicture::new(copy)
    })
}
/// The pet in the gallery is the one on the main screen.
pub fn pet_gallery_is_installed() -> bool {
    PET.with(|pet| {
        let pet = pet.borrow();
        matches!((&pet.gallery, &pet.installed), (Some(a), Some(b)) if a.bytes() == b.bytes())
    })
}
pub fn handle_pet_tapped() {
    PET.with(|pet| {
        let pet = &mut *pet.borrow_mut();
        pet.player.tap();
        pet.until = 0;
    });
    pet_update();
}

fn scene(state: &UiState) -> PetScene {
    let (stats, link) = (stats_snapshot(), connection_get_state());
    PetScene {
        link,
        speed: if stats.backwards { -stats.speed } else { stats.speed },
        warning: !state.get_board_state_message().is_empty(),
        board_low: link == ConnectionState::Connected && stats.battery_percentage <= PET_LOW_BATTERY,
        // No voltage: not measured yet.
        remote_low: stats.remote_battery_voltage > 0 && stats.remote_battery_percentage <= PET_LOW_BATTERY,
        charge: stats.charge_state,
        pocket_mode: is_pocket_mode_enabled(),
    }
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
        if now < pet.until && !(gallery && pet.shown.is_some_and(|(animation, _)| animation != chosen)) {
            return;
        }
        let picture = if gallery && state.get_pets_page() > 0 { &pet.gallery } else { &pet.installed };
        let Some(picture) = picture else { return };
        let frame = match screen {
            Screen::Pets => {
                let column =
                    pet.shown.filter(|(animation, _)| *animation == chosen).map_or(0, |(_, column)| column + 1);
                Some(PetFrame { animation: chosen, column: column % chosen.frames(), ms: CALM })
            }
            Screen::Stats | Screen::Charge => pet.player.next(scene(&state)),
            // Stands ready for the next page.
            _ if pet.shown.is_none() => Some(PetFrame { animation: Animation::Idle, column: 0, ms: CALM }),
            _ => return,
        };
        pet.until = now + frame.map_or(CALM, |frame| frame.ms);
        let shown = frame.map(|frame| (frame.animation, frame.column));
        if shown == pet.shown {
            return;
        }
        pet.shown = shown;
        state.set_pet_image(shown.map_or_else(Image::default, |(animation, column)| {
            let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(PET_FRAME.0 as u32, PET_FRAME.1 as u32);
            for (pixel, [r, g, b, a]) in
                pixels.make_mut_slice().iter_mut().zip(picture.frame(animation as usize, column))
            {
                *pixel = Rgba8Pixel::new(r, g, b, a);
            }
            Image::from_rgba8_premultiplied(pixels)
        }));
    });
}
