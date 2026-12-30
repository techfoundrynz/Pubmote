//! The Update page: looks for a newer firmware and installs it.
//!
//! Entering the page hands the radio to Wi-Fi, leaving it gives the radio back. In
//! between [`update_screen_task`] does the work of the current step.
use crate::screens::ui_access::{global, on_ui, screen_from_raw, set_screen};
use crate::{screens::wifi_screen::wifi_return_to, ui_operation::*};
use alloc::{boxed::Box, format, string::String, vec::Vec};
use core::{
    ffi::CStr,
    sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicUsize, Ordering::SeqCst},
};
use embassy_futures::select::{Either, select};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use embassy_time::{Duration, with_timeout};
use pm_hal::{
    EspErr, EspResult, exec, loge, logi, logw,
    sync::{Critical, Mutex},
};
use pm_net::{update::*, wifi::*};
use pm_services::radio_session::{radio_session_begin, radio_session_end};
use pm_settings::records::{get_wifi_password, get_wifi_ssid};
use pm_ui::{
    Screen, UiState,
    slint::{ComponentHandle, SharedString},
};

const TAG: &CStr = c"PUBREMOTE-UPDATE_SCREEN";
const RSSI_LOG_EVERY: Duration = Duration::from_secs(1);

/// The numbers are in the log.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Step {
    Preparing,
    Start,
    Connecting,
    CheckingUpdate,
    UpdateAvailable,
    NoUpdate,
    InProgress,
    Complete,
    NoWifi,
    Error,
    StartupError,
}
static STEP: Critical<Step> = Critical::new(Step::Start);
/// The page is open and nobody has asked to leave it.
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// A session runs or starts. It then restores the radio itself.
static RUNNING: AtomicBool = AtomicBool::new(false);
/// The radio is not with the board link.
static OWNED: AtomicBool = AtomicBool::new(false);
static LEAVING: AtomicBool = AtomicBool::new(false);
/// Counts the visits, so that a late text of an old one is not shown.
static GENERATION: AtomicU32 = AtomicU32::new(0);
/// Where to go once the radio is restored: a `Screen`.
static DESTINATION: AtomicI32 = AtomicI32::new(Screen::About as i32);
static GATE: OtaGate = OtaGate::new();
static OFFERS: Mutex<Vec<Offer>> = Mutex::new(Vec::new());
static SELECTED: AtomicUsize = AtomicUsize::new(0);
/// The radio is ready for a session.
static START: Signal<CriticalSectionRawMutex, ()> = Signal::new();
/// The step or `ACTIVE` has changed.
static CHANGED: Signal<CriticalSectionRawMutex, ()> = Signal::new();

struct Control;
impl OtaControl for Control {
    fn cancelled(&self) -> bool {
        !ACTIVE.load(SeqCst) || GATE.is_cancelled()
    }
    fn begin_commit(&self) -> bool {
        GATE.begin_commit()
    }
}

/// Shows the text and the buttons of the current step.
fn show_step() {
    if !ACTIVE.load(SeqCst) {
        return;
    }
    let network = |default: &str| Some(get_wifi_ssid()).filter(|s| !s.is_empty()).unwrap_or_else(|| default.into());
    let step = STEP.get();
    let (body, button, enabled): (String, _, _) = match step {
        Step::Preparing => ("Preparing Wi-Fi...".into(), "Next", false),
        Step::Start => (format!("Click next to connect to {}", network("configured Wi-Fi")), "Next", true),
        Step::Connecting => (format!("Connecting to {}...", network("Wi-Fi")), "Next", false),
        Step::CheckingUpdate => ("Checking for updates...".into(), "Next", false),
        Step::UpdateAvailable => ("Choose update".into(), "Next", true),
        Step::NoUpdate => ("No updates available".into(), "Exit", true),
        Step::InProgress => ("Downloading update...".into(), "Next", false),
        Step::Complete => ("Update complete".into(), "Reboot", true),
        Step::Error => ("An error occurred during update".into(), "Retry", true),
        Step::StartupError => ("Could not start updater. Exit to restore the board connection.".into(), "Exit", true),
        Step::NoWifi => {
            ("No Wi-Fi network saved. Set one up on this remote to check for updates.".into(), "Set up Wi-Fi", true)
        }
    };
    show(move |state| {
        state.set_update_body(body.into());
        state.set_update_show_dropdown(step == Step::UpdateAvailable);
        state.set_update_primary_text(button.into());
        state.set_update_primary_enabled(enabled);
        if step == Step::UpdateAvailable {
            let names: Vec<SharedString> = OFFERS.lock().iter().map(|o| o.name.as_str().into()).collect();
            state.set_updates(names.as_slice().into());
        }
    });
}
/// Changes the page, unless the user has left it by then.
fn show(f: impl FnOnce(UiState) + Send + 'static) {
    let token = GENERATION.load(SeqCst);
    on_ui(move |ui| {
        if ACTIVE.load(SeqCst) && token == GENERATION.load(SeqCst) {
            f(ui.global());
        }
    });
}
/// Shows the progress of the download. Runs on the thread of the download.
fn show_progress(text: &str) {
    if ACTIVE.load(SeqCst) {
        let body = String::from(text);
        show(move |state| state.set_update_body(body.into()));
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
                let text = "Could not restore board radio. Back retries.";
                global(|state| state.set_update_body(text.into()));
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
        STEP.set(Step::Start);
        START.signal(());
    } else {
        RUNNING.store(false, SeqCst);
        STEP.set(Step::StartupError);
        show_step();
    }
}

/// Runs on `System` for good, and does nothing between the visits.
pub async fn update_screen_task() {
    loop {
        START.wait().await;
        session().await;
        end_session();
    }
}
async fn session() {
    logi!(TAG, "update_task started");
    logi!(TAG, "Reading Wi-Fi credentials from NVS...");
    let (ssid, password) = exec::on_worker(|| (get_wifi_ssid(), get_wifi_password())).await;
    logi!(TAG, "Read Wi-Fi credentials. SSID: {ssid}");
    if ssid.is_empty() {
        logw!(TAG, "No Wi-Fi credentials found or read failed!");
        STEP.set(Step::NoWifi);
    }
    let mut shown = None;
    while ACTIVE.load(SeqCst) {
        let step = STEP.get();
        if shown != Some(step) {
            if shown.is_some() {
                logi!(TAG, "Update step changed: {}", step as i32);
            }
            shown = Some(step);
            // Reads the name of the network from flash.
            exec::on_worker(show_step).await;
        }
        let next = match step {
            Step::Connecting => {
                let left = async {
                    while ACTIVE.load(SeqCst) {
                        CHANGED.wait().await;
                    }
                };
                match connect(&ssid, &password, left).await {
                    Ok(()) => Step::CheckingUpdate,
                    Err(_) => Step::Error,
                }
            }
            Step::CheckingUpdate => check_update().await,
            Step::InProgress => install().await,
            // The user decides.
            _ => {
                if with_timeout(RSSI_LOG_EVERY, CHANGED.wait()).await.is_err()
                    && wifi_get_connection_state() == WifiState::Connected
                {
                    logi!(TAG, "WiFi RSSI: {} dBm", wifi_get_rssi());
                }
                continue;
            }
        };
        STEP.set(next);
    }
}
/// Joins the network, unless it is joined already. Gives up when `left` ends.
pub(crate) async fn connect(ssid: &str, password: &str, left: impl Future<Output = ()>) -> EspResult {
    if !wifi_is_initialized() {
        // The last start failed, mostly for lack of internal RAM. One more try.
        wifi_init().await?;
    }
    if wifi_get_connection_state() != WifiState::Connected {
        match select(left, wifi_connect_to_network(ssid, password)).await {
            Either::First(()) => return Err(EspErr::TIMEOUT),
            Either::Second(result) => result?,
        }
    }
    if wifi_get_connection_state() != WifiState::Connected {
        return Err(EspErr::FAIL);
    }
    logi!(TAG, "WiFi Connected. RSSI: {} dBm", wifi_get_rssi());
    Ok(())
}
async fn check_update() -> Step {
    let assets = match fetch_all_asset_urls(pm_board::BOARD).await {
        Ok(assets) => assets,
        Err(error) => {
            loge!(TAG, "Error fetching asset: {error}");
            return Step::Error;
        }
    };
    let (major, minor, patch) = (pm_board::VERSION_MAJOR, pm_board::VERSION_MINOR, pm_board::VERSION_PATCH);
    let offers = newer_releases(&assets, FirmwareVersion { major, minor, patch }, parse_version_string);
    let count = offers.len();
    logi!(TAG, "Available updates count: {count}");
    *OFFERS.lock() = offers;
    if count > 0 { Step::UpdateAvailable } else { Step::NoUpdate }
}
async fn install() -> Step {
    let offer = OFFERS.lock().get(SELECTED.load(SeqCst)).cloned();
    let result = match offer {
        Some(Offer { url, .. }) => {
            logi!(TAG, "Starting OTA update: {url}");
            apply_ota(&url, show_progress, &Control).await
        }
        // The selected release is not in the list.
        None => Err(EspErr::INVALID_ARG),
    };
    GATE.finish();
    match result {
        Ok(()) => {
            logi!(TAG, "OTA successful");
            Step::Complete
        }
        Err(error) => {
            loge!(TAG, "OTA failed: {error}");
            Step::Error
        }
    }
}

pub fn setup_update_properties() {
    GENERATION.fetch_add(1, SeqCst);
    ACTIVE.store(true, SeqCst);
    LEAVING.store(false, SeqCst);
    OFFERS.lock().clear();
    SELECTED.store(0, SeqCst);
    if get_wifi_ssid().is_empty() {
        STEP.set(Step::NoWifi);
        show_step();
        return;
    }
    STEP.set(Step::Preparing);
    show_step();
    ui_processing_begin("Preparing Wi-Fi...");
    OWNED.store(true, SeqCst);
    RUNNING.store(true, SeqCst);
    if radio_session_begin(Box::new(prepared)).is_err() {
        ui_processing_end(None);
        OWNED.store(false, SeqCst);
        RUNNING.store(false, SeqCst);
        STEP.set(Step::StartupError);
        show_step();
    }
}
/// True if the page must stay for now. It then changes the screen by itself, once the radio is restored.
pub fn update_screen_prepare_exit(destination: i32) -> bool {
    // Once the new image is being checked and selected, it is too late to leave.
    if !GATE.request_cancel() {
        return true;
    }
    if !OWNED.load(SeqCst) {
        ACTIVE.store(false, SeqCst);
        return false;
    }
    DESTINATION.store(destination, SeqCst);
    if !LEAVING.swap(true, SeqCst) {
        ACTIVE.store(false, SeqCst);
        GENERATION.fetch_add(1, SeqCst);
        CHANGED.signal(());
        let text = "Restoring board connection...";
        global(|state| {
            state.set_update_primary_enabled(false);
            state.set_update_body(text.into());
        });
        ui_processing_begin(text);
        if !RUNNING.load(SeqCst) {
            restore_radio();
        }
    }
    true
}

pub fn handle_update_primary() {
    let step = STEP.get();
    logi!(TAG, "handle_update_primary called, current_update_step: {}", step as i32);
    let next = match step {
        Step::Start => {
            logi!(TAG, "Transitioning from UPDATE_STEP_START to UPDATE_STEP_CONNECTING");
            Step::Connecting
        }
        Step::UpdateAvailable => {
            logi!(TAG, "Transitioning to UPDATE_STEP_IN_PROGRESS");
            GATE.start();
            Step::InProgress
        }
        Step::NoWifi => {
            wifi_return_to(Screen::Update);
            return set_screen(Screen::Wifi);
        }
        Step::NoUpdate | Step::StartupError => return set_screen(Screen::About),
        Step::Complete => {
            logi!(TAG, "Rebooting device...");
            return ui_restart();
        }
        Step::Error => {
            logi!(TAG, "Transitioning back to UPDATE_STEP_START");
            Step::Start
        }
        // The button is off during these.
        Step::Preparing | Step::Connecting | Step::CheckingUpdate | Step::InProgress => return,
    };
    STEP.set(next);
    CHANGED.signal(());
}
pub fn handle_update_secondary() {
    set_screen(Screen::About);
}
pub fn handle_update_selected(index: i32) {
    if let Ok(index) = usize::try_from(index)
        && index < OFFERS.lock().len()
    {
        SELECTED.store(index, SeqCst);
    }
}

#[cfg(not(target_os = "none"))]
#[doc(hidden)]
pub fn reset() {
    for flag in [&ACTIVE, &RUNNING, &OWNED, &LEAVING] {
        flag.store(false, SeqCst);
    }
    STEP.set(Step::Start);
    GATE.finish();
    START.reset();
    CHANGED.reset();
}
