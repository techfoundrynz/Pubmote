//! The Pets page: a gallery of animated pets on the server, and the installed one, which the Stats page shows too.
//!
//! The first look into the gallery hands the radio to Wi-Fi, leaving the page gives it back. In between
//! [`pets_screen_task`] downloads the page that the user has chosen last. Pictures are only in memory while a page
//! shows them.
use crate::screens::{
    ui_access::{global, on_ui, screen_from_raw, set_screen},
    update_screen::connect,
    wifi_screen::wifi_return_to,
};
use crate::ui_operation::*;
use alloc::{boxed::Box, string::String, vec::Vec};
use core::{
    ffi::CStr,
    sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering::SeqCst},
};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use embassy_time::{Duration, with_timeout};
use pm_core::pets::*;
use pm_hal::{EspErr, EspResult, Pool, exec, heap, loge};
use pm_net::pets::{Part, fetch_pet};
use pm_services::{
    pet_store::*,
    radio_session::{radio_session_begin, radio_session_end},
};
use pm_settings::records::{get_wifi_password, get_wifi_ssid};
use pm_ui::{
    Screen, UiState,
    slint::{ComponentHandle, Image, Model, Rgba8Pixel, SharedPixelBuffer},
};

const TAG: &CStr = c"PUBREMOTE-PETS_SCREEN";
/// The user turns the pages faster than they load. Only a page that stays this long is loaded.
const QUIET: Duration = Duration::from_millis(150);

/// The page is open and nobody has asked to leave it.
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// A session runs or starts. It then restores the radio itself.
static RUNNING: AtomicBool = AtomicBool::new(false);
/// The radio is not with the board link.
static OWNED: AtomicBool = AtomicBool::new(false);
static LEAVING: AtomicBool = AtomicBool::new(false);
/// The number of the wanted page.
static PAGE: AtomicU32 = AtomicU32::new(0);
/// Counts what the user has asked for, so that a late result of something older is not shown.
static REQUEST: AtomicU32 = AtomicU32::new(0);
/// Where to go once the radio is restored: a `Screen`.
static DESTINATION: AtomicI32 = AtomicI32::new(Screen::Menu as i32);
/// The radio is ready for a session.
static START: Signal<CriticalSectionRawMutex, ()> = Signal::new();
/// `REQUEST` or `ACTIVE` has changed.
static CHANGED: Signal<CriticalSectionRawMutex, ()> = Signal::new();

// The button at the bottom, which says what comes next.
const BROWSE: &str = "Browse";
const SET_UP_WIFI: &str = "Set up Wi-Fi";
const RETRY: &str = "Retry";
const APPLY: &str = "Apply";

fn show_button(state: &UiState, text: &str, enabled: bool) {
    state.set_pets_button(text.into());
    state.set_pets_button_enabled(enabled);
}
fn wanted(request: u32) -> bool {
    ACTIVE.load(SeqCst) && request == REQUEST.load(SeqCst)
}
/// Changes the page if this is still what the user wants.
fn show(request: u32, f: impl FnOnce(UiState) + Send + 'static) {
    on_ui(move |ui| {
        if wanted(request) {
            f(ui.global());
        }
    });
}
/// `None` without memory for it. Slint itself would stop the firmware.
fn image(row: &[u8]) -> Option<Image> {
    if heap::largest_block(Pool::Psram) < row.len() + 1024 {
        return None;
    }
    let pixels: SharedPixelBuffer<Rgba8Pixel> =
        SharedPixelBuffer::clone_from_slice(row, PET_FRAME.0 * PET_COLUMNS, PET_FRAME.1);
    Some(Image::from_rgba8(pixels))
}

// ---- Installed pet -------------------------------------------------------------------

/// Changes the installed pet, then shows what is stored.
async fn change_installed(change: impl Future<Output = EspResult>) -> EspResult {
    change.await?;
    let (pet, pixels) = exec::on_worker(|| {
        let pet = pet_installed();
        let shown = pet.as_ref().filter(|pet| pet.enabled);
        let pixels = shown.and_then(|pet| pet_pixels(pet).inspect_err(|e| loge!(TAG, "No pet: {e}")).ok());
        (pet, pixels.unwrap_or_default())
    })
    .await;
    on_ui(move |ui| {
        let state = ui.global::<UiState>();
        // The old pictures go first, so both are never in memory.
        state.set_pet_rows(Default::default());
        let rows: Vec<Image> = pixels.chunks(PET_ROW_BYTES).map_while(image).collect();
        state.set_pet_rows(rows.as_slice().into());
        state.set_pet_enabled(pet.as_ref().is_some_and(|pet| pet.enabled));
        state.set_pet_name(pet.map_or(String::new(), |pet| pet.name).into());
    });
    Ok(())
}
pub fn handle_pets_toggle() {
    let enabled = !global(|state| state.get_pet_enabled()).unwrap_or(false);
    let change = async move { exec::on_worker(move || pet_set_enabled(enabled)).await };
    ui_operation_start("Saving pet...", Box::pin(change_installed(change)), None);
}
fn apply(state: &UiState) {
    let mut pixels = Vec::new();
    if pixels.try_reserve_exact(PET_KEPT_ROWS * PET_ROW_BYTES).is_err() {
        return state.set_pets_status("Not enough memory.".into());
    }
    for row in state.get_pets_rows().iter().take(PET_KEPT_ROWS).filter_map(|row| row.to_rgba8()) {
        pixels.extend_from_slice(row.as_bytes());
    }
    let work = change_installed(pet_install(state.get_pets_name().into(), pixels));
    let done = || {
        global(|state| state.set_pets_status("Your pet is on the main screen now.".into()));
    };
    ui_operation_start("Saving pet...", Box::pin(work), Some(Box::new(done)));
}

// ---- Gallery -------------------------------------------------------------------------

/// Runs on `System` for good, and does nothing between the visits.
pub async fn pets_screen_task() {
    let _ = change_installed(async { Ok(()) }).await; // Only reads, so there is no error.
    loop {
        START.wait().await;
        session().await;
        end_session();
    }
}
async fn session() {
    let mut done = None;
    while ACTIVE.load(SeqCst) {
        let request = REQUEST.load(SeqCst);
        if done == Some(request) {
            CHANGED.wait().await;
            continue;
        }
        if with_timeout(QUIET, CHANGED.wait()).await.is_ok() {
            continue;
        }
        done = Some(request);
        let result = load(request).await;
        show(request, move |state| {
            // A row is missing if there was no memory for it.
            let result =
                result.and(if state.get_pets_rows().row_count() == PET_ROWS { Ok(()) } else { Err(EspErr::NO_MEM) });
            if let Err(error) = result {
                loge!(TAG, "Loading failed: {error}");
                state.set_pets_rows(Default::default());
                state.set_pets_status("Could not load this pet.".into());
                show_button(&state, RETRY, true);
            } else {
                state.set_pets_status("".into());
                show_button(&state, APPLY, true);
            }
        });
    }
}
async fn load(request: u32) -> EspResult {
    let (ssid, password) = exec::on_worker(|| (get_wifi_ssid(), get_wifi_password())).await;
    let left = async {
        while ACTIVE.load(SeqCst) {
            CHANGED.wait().await;
        }
    };
    connect(&ssid, &password, left).await?;
    fetch_pet(
        PAGE.load(SeqCst),
        move || wanted(request),
        move |part| show(request, move |state| show_part(&state, part)),
    )
    .await
}
fn show_part(state: &UiState, part: Part) {
    match part {
        Part::Info(pet) => {
            state.set_pets_pages(pet.pages as i32);
            state.set_pets_name(pet.name.into());
        }
        Part::Row(row) => {
            let rows: Vec<Image> = state.get_pets_rows().iter().chain(image(&row)).collect();
            state.set_pets_rows(rows.as_slice().into());
        }
    }
}

fn restored(result: EspResult) {
    on_ui(move |_| {
        ui_processing_end(Some(Box::new(move || {
            LEAVING.store(false, SeqCst);
            if result.is_ok() {
                OWNED.store(false, SeqCst);
                if let Some(screen) = screen_from_raw(DESTINATION.load(SeqCst)) {
                    set_screen(screen);
                }
            } else {
                global(|state| state.set_pets_status("Could not restore board radio. Back retries.".into()));
            }
        })));
    });
}
fn restore_radio() {
    if let Err(error) = radio_session_end(Box::new(restored)) {
        restored(Err(error));
    }
}
fn end_session() {
    RUNNING.store(false, SeqCst);
    restore_radio();
}
/// Wi-Fi has the radio, or could not get it.
fn prepared(result: EspResult) {
    on_ui(|_| ui_processing_end(None));
    if !ACTIVE.load(SeqCst) {
        end_session();
    } else if result.is_ok() {
        START.signal(());
    } else {
        RUNNING.store(false, SeqCst);
        let text = "Could not start Wi-Fi. Back restores the board radio.";
        show(REQUEST.load(SeqCst), |state| state.set_pets_status(text.into()));
    }
}

/// Loads this page of the gallery. The first one is 1.
pub fn handle_pets_browse(page: i32) {
    // After a start that failed the user can only leave.
    if !ACTIVE.load(SeqCst) || OWNED.load(SeqCst) != RUNNING.load(SeqCst) {
        return;
    }
    if !OWNED.load(SeqCst) {
        ui_processing_begin("Starting Wi-Fi...");
        OWNED.store(true, SeqCst);
        RUNNING.store(true, SeqCst);
        if radio_session_begin(Box::new(prepared)).is_err() {
            ui_processing_end(None);
            OWNED.store(false, SeqCst);
            RUNNING.store(false, SeqCst);
            global(|state| state.set_pets_status("Could not start Wi-Fi. Try again.".into()));
            return;
        }
    }
    PAGE.store(page as u32, SeqCst);
    REQUEST.fetch_add(1, SeqCst);
    CHANGED.signal(());
    global(|state| {
        state.set_pets_page(page);
        state.set_pets_name("".into());
        state.set_pets_rows(Default::default());
        state.set_pets_status("Loading...".into());
        show_button(&state, APPLY, false);
    });
}
pub fn handle_pets_primary() {
    global(|state| match state.get_pets_button().as_str() {
        _ if !state.get_pets_button_enabled() => {}
        BROWSE => handle_pets_browse(1),
        RETRY => handle_pets_browse(state.get_pets_page()),
        APPLY => apply(&state),
        SET_UP_WIFI => {
            wifi_return_to(Screen::Pets);
            state.set_screen(Screen::Wifi);
        }
        _ => {}
    });
}

pub fn setup_pets_properties() {
    ACTIVE.store(true, SeqCst);
    LEAVING.store(false, SeqCst);
    global(|state| {
        state.set_pets_page(0);
        state.set_pets_pages(0);
        if get_wifi_ssid().is_empty() {
            state.set_pets_status("The gallery needs Wi-Fi.".into());
            show_button(&state, SET_UP_WIFI, true);
        } else {
            state.set_pets_status("Browsing pauses the board connection.".into());
            show_button(&state, BROWSE, true);
        }
    });
}
pub fn teardown_pets_properties() {
    global(|state| state.set_pets_rows(Default::default()));
}
/// True if the page must stay for now. It then changes the screen by itself, once the radio is restored.
pub fn pets_screen_prepare_exit(destination: i32) -> bool {
    if !OWNED.load(SeqCst) {
        ACTIVE.store(false, SeqCst);
        return false;
    }
    DESTINATION.store(destination, SeqCst);
    if !LEAVING.swap(true, SeqCst) {
        ACTIVE.store(false, SeqCst);
        CHANGED.signal(());
        let text = "Restoring board connection...";
        global(|state| {
            state.set_pets_status(text.into());
            state.set_pets_button_enabled(false);
        });
        ui_processing_begin(text);
        if !RUNNING.load(SeqCst) {
            restore_radio();
        }
    }
    true
}

#[cfg(not(target_os = "none"))]
#[doc(hidden)]
pub fn reset() {
    for flag in [&ACTIVE, &RUNNING, &OWNED, &LEAVING] {
        flag.store(false, SeqCst);
    }
    START.reset();
    CHANGED.reset();
}
