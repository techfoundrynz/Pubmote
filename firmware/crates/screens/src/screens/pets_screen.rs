//! The Pets page: a gallery of animated pets on the server, and the installed one, which the Stats page shows too.
//!
//! The first look into the gallery hands the radio to Wi-Fi, leaving the page gives it back. In between
//! [`pets_screen_task`] downloads the page that the user has chosen last. A picture needs up to 2 MB, so while the
//! gallery is open the installed one is not in memory.
use crate::screens::{
    ui_access::{global, on_ui, screen_from_raw, set_screen},
    update_screen::connect,
    wifi_screen::{close_editor, keyboard_text, open_keyboard, setup_keyboard, wifi_return_to},
};
use crate::{
    ui::{pet::*, ui_local::ui_local},
    ui_operation::*,
};
use alloc::{boxed::Box, string::String, vec::Vec};
use core::{
    cell::RefCell,
    ffi::CStr,
    sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering::SeqCst},
};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use embassy_time::{Duration, with_timeout};
use pm_hal::{EspErr, EspResult, exec, loge, sync::Mutex};
use pm_net::pets::{Part, fetch_pet};
use pm_services::{
    pet_store::*,
    radio_session::{radio_session_begin, radio_session_end},
};
use pm_settings::records::{get_wifi_password, get_wifi_ssid};
use pm_ui::{Screen, UiState, slint::ComponentHandle};

const TAG: &CStr = c"PUBMOTE-PETS_SCREEN";
/// The user turns the pages faster than they load. Only a page that stays this long is loaded.
const QUIET: Duration = Duration::from_millis(150);

/// The page is open and nobody has asked to leave it.
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// A session runs or starts. It then restores the radio itself.
static RUNNING: AtomicBool = AtomicBool::new(false);
/// The radio is not with the board link.
static OWNED: AtomicBool = AtomicBool::new(false);
static LEAVING: AtomicBool = AtomicBool::new(false);
/// The search and the number of the wanted page.
static PAGE: Mutex<(String, u32)> = Mutex::new((String::new(), 0));
/// The file of the pet in the gallery, once it is complete.
static FILE: Mutex<Vec<u8>> = Mutex::new(Vec::new());
/// Counts what the user has asked for, so that a late result of something older is not shown.
static REQUEST: AtomicU32 = AtomicU32::new(0);
/// Where to go once the radio is restored: a `Screen`.
static DESTINATION: AtomicI32 = AtomicI32::new(Screen::Extras as i32);
/// The radio is ready for a session.
static START: Signal<CriticalSectionRawMutex, ()> = Signal::new();
/// `REQUEST` or `ACTIVE` has changed.
static CHANGED: Signal<CriticalSectionRawMutex, ()> = Signal::new();
/// The page is gone, and the picture of the gallery.
static CLOSED: Signal<CriticalSectionRawMutex, ()> = Signal::new();

ui_local! {
    /// The id of the installed pet.
    static INSTALLED_ID: RefCell<String> = RefCell::default();
    /// The id of the pet in the gallery.
    static GALLERY_ID: RefCell<String> = RefCell::default();
}

const SEARCH_MAX: usize = 24;

// The button at the bottom, which says what comes next.
const BROWSE: &str = "Browse";
const SET_UP_WIFI: &str = "Set up";
const RETRY: &str = "Retry";
const SHOW_ALL: &str = "Show all";
const APPLY: &str = "Apply";
const INSTALLED: &str = "Installed";

fn show_button(state: &UiState, text: &str, enabled: bool) {
    state.set_pets_button(text.into());
    state.set_pets_button_enabled(enabled);
}
fn wanted(request: u32) -> bool {
    ACTIVE.load(SeqCst) && request == REQUEST.load(SeqCst)
}
fn show_installed(state: &UiState) {
    state.set_pets_status("On the main screen".into());
    show_button(state, INSTALLED, false);
}
/// Changes the page if this is still what the user wants.
fn show(request: u32, f: impl FnOnce(UiState) + Send + 'static) {
    on_ui(move |ui| {
        if wanted(request) {
            f(ui.global());
        }
    });
}

// ---- Installed pet -------------------------------------------------------------------

/// Changes the installed pet, then shows what is stored. In the gallery there is no memory for the picture.
async fn change_installed(change: impl Future<Output = EspResult>) -> EspResult {
    change.await?;
    let gallery = RUNNING.load(SeqCst);
    let (pet, picture) = exec::on_worker(move || {
        let pet = pet_installed();
        let shown = pet.as_ref().filter(|pet| pet.enabled && !gallery);
        let picture = shown.and_then(|pet| pet_picture(pet).inspect_err(|e| loge!(TAG, "No pet: {e}")).ok());
        (pet, picture)
    })
    .await;
    on_ui(move |ui| {
        let state = ui.global::<UiState>();
        pet_set_installed(picture);
        state.set_pet_enabled(pet.as_ref().is_some_and(|pet| pet.enabled));
        let (name, id) = pet.map_or_else(Default::default, |pet| (pet.name, pet.id));
        state.set_pet_name(name.into());
        INSTALLED_ID.with(|installed| *installed.borrow_mut() = id);
    });
    Ok(())
}
pub fn handle_pets_toggle() {
    let enabled = !global(|state| state.get_pet_enabled()).unwrap_or(false);
    let change = async move { exec::on_worker(move || pet_set_enabled(enabled)).await };
    ui_operation_start("Saving pet...", Box::pin(change_installed(change)), None);
}
fn apply(state: &UiState) {
    let (name, id) = (state.get_pets_name().into(), GALLERY_ID.with(|id| id.borrow().clone()));
    let work = change_installed(async move {
        let file = core::mem::take(&mut *FILE.lock());
        let result = pet_install(name, id, &file).await;
        if result.is_err() {
            // For another try. The page cannot change while this runs.
            *FILE.lock() = file;
        }
        result
    });
    let done = || {
        global(|state| show_installed(&state));
    };
    ui_operation_start("Saving pet...", Box::pin(work), Some(Box::new(done)));
}

// ---- Gallery -------------------------------------------------------------------------

/// Runs on `System` for good, and does nothing between the visits.
pub async fn pets_screen_task() {
    let _ = change_installed(async { Ok(()) }).await; // Only reads, so there is no error.
    loop {
        START.wait().await;
        CLOSED.reset();
        on_ui(|_| pet_set_installed(None));
        session().await;
        end_session();
        CLOSED.wait().await;
        let _ = change_installed(async { Ok(()) }).await;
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
            state.set_pets_progress(-1);
            if result == Err(EspErr::NOT_FOUND) {
                state.set_pets_status("No pets found.".into());
                show_button(&state, SHOW_ALL, true);
            } else if let Err(error) = result {
                loge!(TAG, "Loading failed: {error}");
                drop_gallery();
                state.set_pets_status("Could not load this pet.".into());
                show_button(&state, RETRY, true);
            } else if GALLERY_ID.with(|shown| INSTALLED_ID.with(|id| *shown.borrow() == *id.borrow())) {
                show_installed(&state);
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
    let (search, page) = PAGE.lock().clone();
    fetch_pet(search, page, move || wanted(request), move |part| show(request, move |state| show_part(&state, part)))
        .await
}
fn show_part(state: &UiState, part: Part) {
    match part {
        Part::Info(pet) => {
            state.set_pets_pages(pet.pages as i32);
            state.set_pets_name(pet.name.into());
            GALLERY_ID.with(|id| *id.borrow_mut() = pet.id);
        }
        Part::Progress(percent) => state.set_pets_progress(percent as i32),
        Part::Preview(picture) => pet_set_gallery(Some(picture)),
        Part::Picture(picture, file) => {
            pet_set_gallery(Some(picture));
            *FILE.lock() = file;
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
                // Makes room for the text.
                drop_gallery();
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
        show(REQUEST.load(SeqCst), |state| {
            state.set_pets_progress(-1);
            state.set_pets_status(text.into());
        });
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
    PAGE.lock().1 = page as u32;
    REQUEST.fetch_add(1, SeqCst);
    CHANGED.signal(());
    global(|state| {
        state.set_pets_page(page);
        state.set_pets_animation(0);
        state.set_pets_name("".into());
        drop_gallery();
        state.set_pets_status("Loading...".into());
        state.set_pets_progress(0);
        show_button(&state, APPLY, false);
    });
}
fn drop_gallery() {
    pet_set_gallery(None);
    GALLERY_ID.with(|id| id.take());
    *FILE.lock() = Vec::new();
}
/// Shows the pets that fit to this text.
fn search(state: &UiState, text: String) {
    state.set_pets_search(text.as_str().into());
    state.set_pets_pages(0);
    PAGE.lock().0 = text;
    handle_pets_browse(1);
}
pub fn handle_pets_find() {
    global(|state| open_keyboard("SEARCH PETS", false, &state.get_pets_search(), SEARCH_MAX));
}
fn search_done() {
    let text = keyboard_text().trim().into();
    close_editor();
    global(|state| {
        if state.get_pets_search() != text {
            search(&state, text);
        }
    });
}
pub fn handle_pets_primary() {
    global(|state| match state.get_pets_button().as_str() {
        _ if !state.get_pets_button_enabled() => {}
        BROWSE => handle_pets_browse(1),
        RETRY => handle_pets_browse(state.get_pets_page()),
        SHOW_ALL => search(&state, String::new()),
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
        state.set_pets_animation(0);
        state.set_pets_page(0);
        state.set_pets_pages(0);
        state.set_pets_search("".into());
        PAGE.lock().0.clear();
        setup_keyboard(&state, search_done);
        state.set_pets_progress(-1);
        if get_wifi_ssid().is_empty() {
            state.set_pets_status("The gallery needs Wi-Fi.".into());
            show_button(&state, SET_UP_WIFI, true);
        } else {
            state.set_pets_status("Browsing pauses the board link.".into());
            show_button(&state, BROWSE, true);
        }
    });
}
pub fn teardown_pets_properties() {
    drop_gallery();
    CLOSED.signal(());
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
        close_editor();
        let text = "Restoring board connection...";
        global(|state| {
            state.set_pets_progress(-1);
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
    CLOSED.reset();
}
