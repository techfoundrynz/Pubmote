//! The Wi-Fi page: scan, password entry, and the saved network.
//!
//! The first scan or join hands the radio to Wi-Fi, leaving the page gives it back.
//! In between [`wifi_screen_task`] works on the requests of the page.
use crate::screens::ui_access::{global, on_ui, screen_from_raw, set_screen};
use crate::{ui::ui_local::ui_local, ui_operation::*};
use alloc::{boxed::Box, format, string::String, vec::Vec};
use core::{
    cell::{Cell, RefCell},
    net::Ipv4Addr,
    sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst},
};
use embassy_futures::select::{Either, Either3, select, select3};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel, signal::Signal};
use embassy_time::Timer;
use pm_core::keypad::Keypad;
use pm_hal::{EspErr, EspResult, exec, time};
use pm_net::wifi::*;
use pm_services::radio_session::{radio_session_begin, radio_session_end};
use pm_settings::records::{get_wifi_password, get_wifi_ssid, save_wifi_password, save_wifi_ssid};
use pm_ui::{
    Screen, UiState,
    slint::{ComponentHandle, SharedString},
};

const STATUS_EVERY_MS: u64 = 1000;
const MAX_SSID: usize = 32;
const MAX_PASSWORD: usize = 64;

enum Job {
    Scan,
    Join { ssid: String, password: String },
}
struct Request {
    job: Job,
    /// The value of `OPERATION`.
    operation: u32,
}
static REQUESTS: Channel<CriticalSectionRawMutex, Request, 1> = Channel::new();
/// The page is open and nobody has asked to leave it.
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// The radio is not with the board link.
static PAUSED: AtomicBool = AtomicBool::new(false);
/// A session runs or starts. It then restores the radio itself.
static RUNNING: AtomicBool = AtomicBool::new(false);
static LEAVING: AtomicBool = AtomicBool::new(false);
/// Counts the visits of the page and the requests, so that late results are not shown.
static GENERATION: AtomicU32 = AtomicU32::new(0);
static OPERATION: AtomicU32 = AtomicU32::new(0);
/// The radio is ready for a session of this generation.
static START: Signal<CriticalSectionRawMutex, u32> = Signal::new();
/// The user wants to leave.
static LEFT: Signal<CriticalSectionRawMutex, ()> = Signal::new();

ui_local! {
    static DESTINATION: Cell<Screen> = Cell::new(Screen::Menu);
    static RETURN_SCREEN: Cell<Screen> = Cell::new(Screen::Menu);
    static EDITOR: RefCell<Keypad> = RefCell::default();
    static EDITING_PASSWORD: Cell<bool> = Cell::new(false);
    static SELECTED_SSID: RefCell<String> = RefCell::default();
    static FOUND: RefCell<Vec<WifiNetwork>> = RefCell::default();
}
fn editor<R>(f: impl FnOnce(&mut Keypad) -> R) -> R {
    EDITOR.with(|e| f(&mut e.borrow_mut()))
}
fn ui(f: impl FnOnce(UiState)) {
    global(f);
}

fn current_session(token: u32) -> bool {
    ACTIVE.load(SeqCst) && token == GENERATION.load(SeqCst)
}
/// Changes the page if this request is still the last one of this visit.
fn show(token: u32, operation: u32, f: impl FnOnce(UiState) + Send + 'static) {
    on_ui(move |ui| {
        if current_session(token) && operation == OPERATION.load(SeqCst) {
            f(ui.global());
        }
    });
}
fn show_status(token: u32, operation: u32, text: impl Into<String>, busy: bool) {
    let text = text.into();
    show(token, operation, move |state| {
        state.set_wifi_status(text.into());
        state.set_wifi_busy(busy);
    });
}

// ---- Session -----------------------------------------------------------------------

/// Runs on `System` for good, and does nothing between the visits.
pub async fn wifi_screen_task() {
    loop {
        let token = START.wait().await;
        session(token).await;
        end_session();
    }
}
async fn session(token: u32) {
    let mut joined = Joined { ssid: String::new(), saved: true };
    let mut last_state = WifiState::Disconnected;
    // Set for an older visit perhaps. `current_session` tells about this one.
    LEFT.reset();
    while current_session(token) {
        let operation = OPERATION.load(SeqCst);
        match select3(LEFT.wait(), REQUESTS.receive(), Timer::after_millis(STATUS_EVERY_MS)).await {
            Either3::First(()) => {}
            Either3::Second(Request { job, operation }) => match job {
                Job::Scan => scan(token, operation).await,
                Job::Join { ssid, password } => {
                    if let Some(now) = join(token, operation, ssid, password).await {
                        joined = now;
                    }
                    // `join` has shown the result. Only a later change is news.
                    last_state = wifi_get_connection_state();
                }
            },
            Either3::Third(()) => {
                let state = wifi_get_connection_state();
                match state {
                    WifiState::Connected => show_status(token, operation, joined.text(), false),
                    _ if state == last_state => {}
                    WifiState::Connecting | WifiState::Reconnecting => {
                        show_status(token, operation, "Connection lost. Reconnecting...", false);
                    }
                    WifiState::Disconnected => {
                        show_status(token, operation, "Disconnected. Scan or reconnect.", false);
                    }
                }
                last_state = state;
            }
        }
    }
}
struct Joined {
    ssid: String,
    saved: bool,
}
impl Joined {
    fn text(&self) -> String {
        let ip = wifi_get_ip().unwrap_or(Ipv4Addr::UNSPECIFIED);
        let note = if self.saved { "" } else { "\nCould not save network" };
        format!("{}\n{ip} | {} dBm{note}", self.ssid, wifi_get_rssi())
    }
}
async fn scan(token: u32, operation: u32) {
    show_status(token, operation, "Scanning...", true);
    let result = wifi_scan_networks().await;
    let failed = result.is_err();
    let mut networks = result.unwrap_or_default();
    networks.sort_by_key(|n| core::cmp::Reverse(n.rssi));
    show(token, operation, move |state| {
        let rows: Vec<pm_ui::WifiNetwork> = networks
            .iter()
            .map(|n| pm_ui::WifiNetwork {
                ssid: n.ssid.as_str().into(),
                detail: format!("{} {}", if n.password_protected { "Lock" } else { "Open" }, n.rssi).into(),
            })
            .collect();
        state.set_wifi_networks(rows.as_slice().into());
        state.set_wifi_busy(false);
        let text = match (failed, networks.is_empty()) {
            (true, _) => "Scan failed. Try again.",
            (false, true) => "No networks found.",
            (false, false) => "Choose a network",
        };
        state.set_wifi_status(text.into());
        FOUND.with(|found| *found.borrow_mut() = networks);
    });
}
/// `None` if there is no connection.
async fn join(token: u32, operation: u32, ssid: String, password: String) -> Option<Joined> {
    wifi_set_auto_reconnect(false);
    let _ = wifi_disconnect(); // fine if there was none
    show_status(token, operation, "Connecting...", true);
    let left = async {
        while current_session(token) {
            LEFT.wait().await;
        }
    };
    let result = match select(left, wifi_connect_to_network(&ssid, &password)).await {
        Either::First(()) => Err(EspErr::TIMEOUT),
        Either::Second(result) => result,
    };
    if let Err(error) = result {
        show(token, operation, move |state| {
            state.set_wifi_status("Not connected".into());
            state.set_wifi_busy(false);
            if error == EspErr::WIFI_PASSWORD {
                wrong_password(ssid, password);
            } else {
                message("Connection failed", "Move closer or try another network.");
            }
        });
        return None;
    }
    if !current_session(token) {
        return None;
    }
    let (ssid, saved) = exec::on_worker(move || {
        let saved = save_network(&ssid, &password).is_ok();
        (ssid, saved)
    })
    .await;
    show(token, operation, |state| show_saved_network(&state));
    show_status(
        token,
        operation,
        if saved { "Connected. Network saved." } else { "Connected, but saving failed." },
        false,
    );
    wifi_set_auto_reconnect(true);
    Some(Joined { ssid, saved })
}
/// The name goes first, so that an interrupted save cannot give the old network the new password.
fn save_network(ssid: &str, password: &str) -> EspResult {
    save_wifi_ssid("")?;
    save_wifi_password(password)?;
    save_wifi_ssid(ssid)
}

fn restored(result: EspResult) {
    on_ui(move |_| {
        ui_processing_end(Some(Box::new(move || {
            LEAVING.store(false, SeqCst);
            if result.is_ok() {
                PAUSED.store(false, SeqCst);
                set_screen(DESTINATION.with(Cell::get));
            } else {
                ui(|state| {
                    state.set_wifi_status("Could not restore board radio. Back retries.".into());
                    state.set_wifi_busy(true);
                });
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
fn prepared(token: u32, result: EspResult) {
    on_ui(|_| ui_processing_end(None));
    if !current_session(token) {
        end_session();
    } else if result.is_ok() {
        START.signal(token);
    } else {
        RUNNING.store(false, SeqCst);
        let text = "Could not start Wi-Fi. Back restores the board radio.";
        show_status(token, OPERATION.load(SeqCst), text, true);
    }
}

// ---- Page ---------------------------------------------------------------------------

fn submit(job: Job) {
    let busy = global(|state| state.get_wifi_busy()).unwrap_or(true);
    if busy || !ACTIVE.load(SeqCst) {
        return;
    }
    let set_status = |text: &str| ui(|state| state.set_wifi_status(text.into()));
    let text = if matches!(job, Job::Scan) { "Starting scan..." } else { "Connecting..." };
    let operation = OPERATION.fetch_add(1, SeqCst).wrapping_add(1);
    if REQUESTS.try_send(Request { job, operation }).is_err() {
        return set_status("Wi-Fi is busy. Try again.");
    }
    if !RUNNING.swap(true, SeqCst) {
        PAUSED.store(true, SeqCst);
        let token = GENERATION.load(SeqCst);
        ui_processing_begin("Starting Wi-Fi...");
        if radio_session_begin(Box::new(move |result| prepared(token, result))).is_err() {
            ui_processing_end(None);
            RUNNING.store(false, SeqCst);
            PAUSED.store(false, SeqCst);
            REQUESTS.clear();
            return set_status("Could not start Wi-Fi. Try again.");
        }
    }
    ui(|state| state.set_wifi_busy(true));
    set_status(text);
}
fn connect(ssid: String, password: String) {
    if (1..=MAX_SSID).contains(&ssid.len()) && password.len() <= MAX_PASSWORD {
        submit(Job::Join { ssid, password });
    }
}

fn show_saved_network(state: &UiState) {
    state.set_wifi_saved(get_wifi_ssid().into());
}
fn show_key_labels() {
    let (labels, mode) =
        editor(|e| ((0..12).map(|i| e.label(i).into()).collect::<Vec<SharedString>>(), e.current_mode()));
    ui(|state| {
        state.set_wifi_keys(labels.as_slice().into());
        state.set_wifi_mode_label(["123", "#+=", "abc"][mode].into());
    });
}
fn show_editor() {
    let value = editor(|e| String::from(e.value()));
    ui(|state| {
        state.set_wifi_masked_value("*".repeat(value.len()).into());
        state.set_wifi_value(value.into());
    });
}
fn open_editor(password: bool, initial: &str) {
    EDITING_PASSWORD.with(|e| e.set(password));
    let (heading, limit) = if password { ("PASSWORD", MAX_PASSWORD) } else { ("NETWORK NAME", MAX_SSID) };
    open_keyboard(heading, password, initial, limit);
}
/// Shows the keyboard on this page or on another one that has called [`setup_keyboard`].
pub fn open_keyboard(heading: &str, secret: bool, initial: &str, limit: usize) {
    editor(|e| e.reset(initial, limit));
    ui(|state| {
        state.set_wifi_secret(secret);
        state.set_wifi_revealed(false);
        state.set_wifi_heading(heading.into());
    });
    show_key_labels();
    show_editor();
    ui(|state| state.set_wifi_editing(true));
}
pub fn close_editor() {
    editor(|e| e.reset("", MAX_SSID));
    ui(|state| {
        state.set_wifi_editing(false);
        state.set_wifi_value("".into());
        state.set_wifi_masked_value("".into());
        state.set_wifi_revealed(false);
    });
}
fn close_dialog() {
    ui(|state| state.set_show_confirm_dialog(false));
}
fn input_error(text: &str) {
    message("Check input", text);
}
fn message(title: &str, text: &str) {
    ui(|state| {
        state.on_confirm_dialog_accepted(close_dialog);
        state.on_confirm_dialog_rejected(close_dialog);
        state.set_confirm_dialog_title(title.into());
        state.set_confirm_dialog_message(text.into());
        state.set_confirm_dialog_confirm_text("OK".into());
        state.set_confirm_dialog_show_cancel(false);
        state.set_show_confirm_dialog(true);
    });
}
/// Typing on the remote is slow, so the user can correct the password that was tried.
fn wrong_password(ssid: String, password: String) {
    ui(|state| {
        state.on_confirm_dialog_accepted(move || {
            close_dialog();
            SELECTED_SSID.with(|s| s.borrow_mut().clone_from(&ssid));
            open_editor(true, &password);
        });
        state.on_confirm_dialog_rejected(close_dialog);
        state.set_confirm_dialog_title("Connection failed".into());
        state.set_confirm_dialog_message("Check the password and try again.".into());
        state.set_confirm_dialog_confirm_text("Edit password".into());
        state.set_confirm_dialog_cancel_text("Close".into());
        state.set_show_confirm_dialog(true);
    });
}
/// Empty for an open network, 8 to 63 bytes, or 64 hex digits.
fn valid_password(password: &str) -> bool {
    match password.len() {
        0 | 8..=63 => true,
        64 => password.bytes().all(|c| c.is_ascii_hexdigit()),
        _ => false,
    }
}

fn select_network(index: i32) {
    let network = FOUND.with(|found| usize::try_from(index).ok().and_then(|index| found.borrow().get(index).cloned()));
    let Some(WifiNetwork { ssid, password_protected, .. }) = network else { return };
    SELECTED_SSID.with(|s| s.borrow_mut().clone_from(&ssid));
    if !password_protected {
        return connect(ssid, String::new());
    }
    let password = if get_wifi_ssid() == ssid { get_wifi_password() } else { String::new() };
    open_editor(true, &password);
}
fn connect_saved() {
    // An empty name is refused by `connect`.
    connect(get_wifi_ssid(), get_wifi_password());
}
fn forget_network() {
    let forget = || {
        close_dialog();
        ui_operation_start(
            "Forgetting network...",
            Box::pin(exec::on_worker(|| {
                let (ssid, password) = (save_wifi_ssid(""), save_wifi_password(""));
                ssid.and(password)
            })),
            Some(Box::new(|| {
                ui(|state| {
                    show_saved_network(&state);
                    state.set_wifi_status("Saved network forgotten.".into());
                });
            })),
        );
    };
    ui(|state| {
        state.on_confirm_dialog_accepted(forget);
        state.on_confirm_dialog_rejected(close_dialog);
        state.set_confirm_dialog_title("Forget network?".into());
        state.set_confirm_dialog_message("Remove the saved Wi-Fi credentials?".into());
        state.set_confirm_dialog_confirm_text("Forget".into());
        state.set_show_confirm_dialog(true);
    });
}
fn press_key(key: i32) {
    let case_changed = editor(|e| {
        let before = e.is_uppercase();
        e.press(key, time::now_ms() as u64);
        before != e.is_uppercase()
    });
    if case_changed {
        show_key_labels();
    }
    show_editor();
}
/// What the user has typed.
pub fn keyboard_text() -> String {
    editor(|e| {
        e.commit();
        String::from(e.value())
    })
}
/// `done` is for the button of that name.
pub fn setup_keyboard(state: &UiState, done: fn()) {
    state.on_wifi_key(press_key);
    state.on_wifi_mode(|| {
        editor(Keypad::next_mode);
        show_key_labels();
        show_editor();
    });
    state.on_wifi_cancel(close_editor);
    state.on_wifi_done(done);
}
fn editor_done() {
    let value = keyboard_text();
    if !EDITING_PASSWORD.with(Cell::get) {
        if value.is_empty() {
            return input_error("Enter a network name.");
        }
        SELECTED_SSID.with(|s| *s.borrow_mut() = value);
        open_editor(true, "");
    } else if valid_password(&value) {
        close_editor();
        connect(SELECTED_SSID.with(|s| s.borrow().clone()), value);
    } else {
        input_error("Use 8–63 password bytes or 64 hex digits. Leave empty for an open network.");
    }
}

pub fn setup_wifi_properties() {
    ACTIVE.store(true, SeqCst);
    LEAVING.store(false, SeqCst);
    GENERATION.fetch_add(1, SeqCst);
    REQUESTS.clear();
    ui(|state| {
        state.set_wifi_busy(false);
        state.set_wifi_status("Scanning or connecting pauses your board radio. Back reconnects it.".into());
        show_saved_network(&state);
        state.set_wifi_networks(Default::default());
        state.on_wifi_scan(|| submit(Job::Scan));
        state.on_wifi_manual(|| {
            SELECTED_SSID.with(|s| s.borrow_mut().clear());
            open_editor(false, "");
        });
        state.on_wifi_select(select_network);
        state.on_wifi_connect_saved(connect_saved);
        state.on_wifi_forget(forget_network);
        setup_keyboard(&state, editor_done);
        state.on_wifi_back(|| set_screen(RETURN_SCREEN.with(Cell::get)));
    });
    close_editor();
}
pub fn teardown_wifi_properties() {
    ACTIVE.store(false, SeqCst);
    GENERATION.fetch_add(1, SeqCst);
    close_editor();
    SELECTED_SSID.with(|s| s.borrow_mut().clear());
    FOUND.with(|f| f.borrow_mut().clear());
}
/// Back leads to this screen, for this visit.
pub fn wifi_return_to(screen: Screen) {
    RETURN_SCREEN.with(|r| r.set(screen));
}
/// True if the page must stay for now. It then changes the screen by itself, once the radio is restored.
pub fn wifi_screen_prepare_exit(destination: i32) -> bool {
    if !PAUSED.load(SeqCst) {
        RETURN_SCREEN.with(|r| r.set(Screen::Menu));
        return false;
    }
    if let Some(screen) = screen_from_raw(destination) {
        DESTINATION.with(|d| d.set(screen));
    }
    if !LEAVING.swap(true, SeqCst) {
        ACTIVE.store(false, SeqCst);
        GENERATION.fetch_add(1, SeqCst);
        LEFT.signal(());
        close_editor();
        let text = "Restoring board connection...";
        ui(|state| {
            state.set_wifi_busy(true);
            state.set_wifi_status(text.into());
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
    for flag in [&ACTIVE, &PAUSED, &RUNNING, &LEAVING] {
        flag.store(false, SeqCst);
    }
    REQUESTS.clear();
    START.reset();
    LEFT.reset();
}
