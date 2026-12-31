//! The update screen, the Wi-Fi screen and the Pets screen with everything below them: the hand-over of the radio, the
//! station, the IP stack, TLS and the flash. Only the radio, the access point and the server are simulated.
#[path = "../../net/tests/common/https.rs"]
mod https;
#[path = "../../net/tests/common/router.rs"]
mod router;

use pm_control::{
    comms::{self, *},
    connection::{self, *},
    receiver::{self, *},
    transmitter::{self, *},
};
use pm_core::pets::*;
use pm_hal::{
    ApRecord, EspErr, StationEvent,
    fake::{self, exec, flash, nvs, wifi_core, wifi_sta, wifi_sta::Call},
    time::now_ms,
};
use pm_net::wifi::{self, *};
use pm_screens::{
    display::event_loop::fake::Ui,
    screens::{
        pets_screen::{self, *},
        update_screen::{self, *},
        wifi_screen::{self, *},
    },
    ui_operation::{TEST_HOOKS, ui_processing_active},
};
use pm_services::{game_store::game_command, pet_store::*, radio_session::*};
use pm_settings::{records::*, state::*};
use pm_ui::{Screen, slint::Model};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

const ASSET: &str = "https://github.com/techfoundrynz/Pubmote/releases/download/v99.0.0/x.bin";
const RESTORED: Screen = Screen::About;

#[derive(Clone, Copy, PartialEq)]
enum Join {
    Accepted,
    Refused,
    WrongPassword,
    /// No answer at all.
    Ignored,
}
struct Test {
    ui: Ui,
    /// Answers all requests. A test can replace it.
    server: Rc<RefCell<https::Handler>>,
    /// What the access point does.
    joins: Rc<Cell<Join>>,
    _guard: pm_hal::fake::Guard,
}
/// The remote with a running board link, and the splash screen.
fn start() -> Test {
    start_with(|| ())
}
/// The same, with something in the flash.
fn start_with(prepare: impl FnOnce()) -> Test {
    let _guard = fake::start();
    prepare();
    TEST_HOOKS.set(None);
    comms::fake::reset();
    connection::fake::reset();
    receiver::fake::reset();
    transmitter::fake::reset();
    wifi::reset();
    update_screen::reset();
    wifi_screen::reset();
    pets_screen::reset();
    settings_state_init(&SettingsSnapshot::ZERO);
    let (stack, _) = router::start();
    let server: Rc<RefCell<https::Handler>> = Rc::new(RefCell::new(Rc::new(releases)));
    let answer = server.clone();
    https::start(stack, move |request| {
        let handler = answer.borrow().clone();
        handler(request)
    });
    exec::spawn(radio_session_task());
    exec::spawn(pm_services::restart::restart_task());
    exec::spawn(connection_task());
    exec::spawn(receiver_task());
    exec::spawn(transmitter_task());
    exec::spawn(wifi_task());
    exec::spawn(net_driver_task());
    exec::spawn(net_task());
    exec::spawn(update_screen_task());
    exec::spawn(wifi_screen_task());
    let joins = Rc::new(Cell::new(Join::Accepted));
    exec::spawn(access_point(joins.clone()));
    exec::block_on(radio_start());
    let ui = Ui::new();
    ui.start_navigation();
    exec::spawn(pets_screen_task());
    Test { ui, server, joins, _guard }
}
/// Answers each connect or disconnect call after 50 ms.
async fn access_point(joins: Rc<Cell<Join>>) {
    let mut seen = 0;
    loop {
        embassy_time::Timer::after_millis(10).await;
        let call = wifi_sta::with(|s| {
            // Tests empty the list.
            seen = seen.min(s.calls.len());
            let call = s.calls[seen..].first().cloned();
            seen += call.is_some() as usize;
            call
        });
        match call {
            Some(Call::Connect) => {
                embassy_time::Timer::after_millis(50).await;
                match joins.get() {
                    Join::Accepted => {
                        wifi_sta::with(|s| s.rssi = Some(-50));
                        wifi_sta::set_link(true);
                    }
                    Join::Refused => wifi_sta::emit(StationEvent::Disconnected { reason: 201 }),
                    Join::WrongPassword => wifi_sta::emit(StationEvent::Disconnected { reason: 15 }),
                    Join::Ignored => {}
                }
            }
            Some(Call::Disconnect) => {
                wifi_sta::with(|s| s.rssi = None);
                wifi_sta::set_link(false);
            }
            _ => {}
        }
    }
}
fn image() -> Vec<u8> {
    let text = include_str!("../../../tests/golden/ota/image_check.txt");
    let hex = text.lines().next().unwrap().strip_prefix("image ").unwrap();
    (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect()
}
fn list(stable: &str, prerelease: &str) -> Vec<u8> {
    let release = |tag: &str| match tag {
        "" => "null".into(),
        tag => format!(r#"{{"url":"{ASSET}","tag":"{tag}"}}"#),
    };
    let (stable, prerelease) = (release(stable), release(prerelease));
    https::ok(format!(r#"{{"stable":{stable},"prerelease":{prerelease},"nightly":null}}"#).as_bytes())
}
fn releases(request: &str) -> Vec<u8> {
    if request.starts_with("GET /ota/v1/releases?") { list("v99.0.0", "v98.0.0") } else { https::ok(&image()) }
}
impl Test {
    fn screen(&self) -> Screen {
        self.ui.state().get_screen()
    }
    fn open(&self, screen: Screen) {
        self.ui.state().set_screen(screen);
        self.ui.run_pending();
    }
    fn body(&self) -> String {
        self.ui.state().get_update_body().into()
    }
    fn status(&self) -> String {
        self.ui.state().get_wifi_status().into()
    }
    fn press_primary(&self) {
        assert!(self.ui.state().get_update_primary_enabled());
        self.ui.state().invoke_update_primary();
        self.ui.run_pending();
    }
    /// Runs until the condition holds, for a minute at most. Tells how long it took.
    #[track_caller]
    fn wait(&self, what: &str, ready: impl Fn(&Test) -> bool) -> i64 {
        let start = now_ms();
        while !ready(self) {
            assert!(now_ms() - start < 60_000, "{what}: {} / {}", self.body(), self.status());
            self.ui.advance_ms(10);
        }
        now_ms() - start
    }
    #[track_caller]
    fn wait_body(&self, text: &str) {
        self.wait(text, |t| t.body() == text && !ui_processing_active());
    }
    /// The dialog stays, and so does the text behind it. Closes it.
    #[track_caller]
    fn wait_dialog(&self, text: &str) {
        let state = self.ui.state();
        self.wait(text, |t| t.ui.state().get_show_confirm_dialog());
        self.ui.advance_ms(5000);
        assert!(state.get_show_confirm_dialog());
        assert_eq!(
            (state.get_confirm_dialog_title().as_str(), state.get_confirm_dialog_message().as_str()),
            ("Connection failed", text)
        );
        assert_eq!(self.status(), "Not connected");
        state.invoke_confirm_dialog_rejected();
        assert!(!state.get_show_confirm_dialog());
    }
    #[track_caller]
    fn wait_status(&self, text: &str) {
        self.wait(text, |t| t.status() == text && !ui_processing_active());
    }
    /// The page has closed and the board link runs again.
    #[track_caller]
    fn wait_restored(&self, screen: Screen) {
        self.ui.run_pending();
        self.wait("restored", |t| t.screen() == screen && !ui_processing_active());
        assert!(comms_is_initialized() && !wifi_is_initialized());
        assert!(connection_get_auto_reconnect());
    }
    /// Opens the update screen and connects.
    fn choose_update(&self) {
        save_wifi_ssid("home").unwrap();
        save_wifi_password("password").unwrap();
        self.open(Screen::Update);
        self.wait_body("Click next to connect to home");
        self.press_primary();
        self.wait_body("Choose update");
    }
}
fn boot_address() -> u32 {
    pm_hal::flash::boot_partition().unwrap().address
}
fn has_log(text: &str) -> bool {
    fake::log::lines().iter().any(|line| line.contains(text))
}

// ---- Update screen ----------------------------------------------------------------------

#[test]
fn update_from_the_first_page_to_the_restart() {
    let t = start();
    save_wifi_ssid("home").unwrap();
    save_wifi_password("password").unwrap();
    t.open(Screen::Update);
    assert_eq!(t.body(), "Preparing Wi-Fi...");
    assert!(ui_processing_active() && !t.ui.state().get_update_primary_enabled());
    t.wait_body("Click next to connect to home");
    assert!(wifi_is_initialized() && !comms_is_initialized());
    // Nothing goes on without the user.
    t.ui.advance_ms(5000);
    assert_eq!(wifi_get_connection_state(), WifiState::Disconnected);
    t.press_primary();
    assert_eq!(t.body(), "Connecting to home...");
    assert!(!t.ui.state().get_update_primary_enabled());
    t.wait_body("Choose update");
    let state = t.ui.state();
    let names: Vec<String> = state.get_updates().iter().map(Into::into).collect();
    assert_eq!(names, ["v99.0.0", "v98.0.0 (Prerelease)"]);
    assert!(state.get_update_show_dropdown());
    t.press_primary();
    t.wait_body("Update complete");
    assert_eq!(state.get_update_primary_text(), "Reboot");
    assert_eq!(boot_address(), 0x70_0000);
    assert!(has_log("Update step changed: 7"));
    // The restart.
    t.press_primary();
    let restarted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| t.ui.advance_ms(1000)));
    assert!(restarted.is_err());
    assert_eq!(fake::system::restarts(), 1);
}
#[test]
fn no_newer_release_ends_on_the_about_page() {
    let t = start();
    *t.server.borrow_mut() = Rc::new(|_| list("v0.0.1", ""));
    save_wifi_ssid("home").unwrap();
    t.open(Screen::Update);
    t.wait_body("Click next to connect to home");
    t.press_primary();
    t.wait_body("No updates available");
    assert_eq!(t.ui.state().get_update_primary_text(), "Exit");
    t.press_primary();
    assert_eq!(t.screen(), Screen::Update, "the page stays until the board link runs");
    assert_eq!(t.body(), "Restoring board connection...");
    t.wait_restored(RESTORED);
}
#[test]
fn errors_can_be_tried_again() {
    let t = start();
    *t.server.borrow_mut() = Rc::new(|_| b"HTTP/1.1 500 Error\r\nContent-Length: 0\r\n\r\n".to_vec());
    save_wifi_ssid("home").unwrap();
    t.open(Screen::Update);
    t.wait_body("Click next to connect to home");
    t.joins.set(Join::Refused);
    t.press_primary();
    t.wait_body("An error occurred during update");
    assert_eq!(t.ui.state().get_update_primary_text(), "Retry");
    t.press_primary();
    t.joins.set(Join::Accepted);
    t.press_primary();
    t.wait_body("An error occurred during update");
    assert!(has_log("Error fetching asset"));
    // This time the network is there already.
    *t.server.borrow_mut() = Rc::new(releases);
    t.press_primary();
    t.press_primary();
    t.wait_body("Choose update");
    // A file that is no image.
    *t.server.borrow_mut() = Rc::new(|_| https::ok(&[0xE9; 5000]));
    t.press_primary();
    t.wait_body("An error occurred during update");
    assert_eq!(boot_address(), 0x1_0000);
    t.ui.state().invoke_update_secondary();
    t.wait_restored(RESTORED);
}
#[test]
fn leaving_while_wifi_starts_or_connects() {
    let t = start();
    save_wifi_ssid("home").unwrap();
    // While the radio changes hands the overlay is up, so only code can leave.
    t.open(Screen::Update);
    assert!(update_screen_prepare_exit(Screen::Menu as i32));
    t.wait_restored(Screen::Menu);
    t.open(Screen::Update);
    t.wait_body("Click next to connect to home");
    t.joins.set(Join::Ignored);
    t.press_primary();
    t.ui.advance_ms(3000);
    assert_eq!(wifi_get_connection_state(), WifiState::Connecting);
    t.ui.state().invoke_update_secondary();
    assert!(t.wait("stop", |_| !wifi_is_initialized()) <= 200);
    t.wait_restored(RESTORED);
}
/// Runs `act` once the first sectors are written.
fn during_download(act: impl FnOnce() + 'static) {
    exec::spawn(async move {
        while flash::content(0x70_1000, 1) == [0xff] {
            embassy_time::Timer::after_millis(1).await;
        }
        act();
    });
}
#[test]
fn leaving_during_the_download_keeps_the_old_firmware() {
    let t = start();
    t.choose_update();
    *t.server.borrow_mut() = Rc::new(|_| https::ok(&vec![0xE9; 1_000_000]));
    during_download(|| assert!(update_screen_prepare_exit(Screen::About as i32)));
    t.press_primary();
    t.wait_restored(RESTORED);
    assert_eq!(boot_address(), 0x1_0000);
    assert_eq!(flash::content(0x70_0000 + 900_000, 1), [0xff], "the download went on");
    // The next visit starts from the beginning.
    *t.server.borrow_mut() = Rc::new(releases);
    t.choose_update();
}
#[test]
fn leaving_after_the_update_keeps_the_new_firmware() {
    let t = start();
    t.choose_update();
    t.press_primary();
    t.wait_body("Update complete");
    t.ui.state().invoke_update_secondary();
    t.wait_restored(RESTORED);
    assert_eq!(boot_address(), 0x70_0000);
}
#[test]
fn without_a_saved_network_the_page_leads_to_the_wifi_page_and_back() {
    let t = start();
    t.open(Screen::Update);
    assert_eq!(t.body(), "No Wi-Fi network saved. Set one up on this remote to check for updates.");
    assert!(comms_is_initialized(), "the board link is not touched");
    t.press_primary();
    assert_eq!(t.screen(), Screen::Wifi);
    t.ui.state().invoke_wifi_back();
    t.ui.run_pending();
    assert_eq!(t.screen(), Screen::Update);
    // The next visit from the menu goes back to the menu.
    t.open(Screen::Wifi);
    t.ui.state().invoke_wifi_back();
    t.ui.run_pending();
    assert_eq!(t.screen(), Screen::Menu);
}
#[test]
fn failed_start_and_failed_restore() {
    let t = start();
    save_wifi_ssid("home").unwrap();
    // Wi-Fi keeps the driver of ESP-NOW, and starting over needs a new one.
    let fail = [(wifi_core::Call::Start, EspErr::NO_MEM), (wifi_core::Call::Init, EspErr::NO_MEM)];
    wifi_core::with(|s| s.fail.extend(fail));
    t.open(Screen::Update);
    t.wait_body("Could not start updater. Exit to restore the board connection.");
    t.press_primary();
    t.wait_body("Could not restore board radio. Back retries.");
    assert_eq!(t.screen(), Screen::Update);
    wifi_core::with(|s| s.fail.clear());
    t.ui.state().invoke_update_secondary();
    t.wait_restored(RESTORED);
}

// ---- Wi-Fi screen -----------------------------------------------------------------------

fn record(ssid: &str, rssi: i8, open: bool) -> ApRecord {
    let mut name = [0; 33];
    name[..ssid.len()].copy_from_slice(ssid.as_bytes());
    ApRecord { ssid: name, rssi, open }
}
impl Test {
    /// Scans, and returns the rows.
    fn scan(&self) -> Vec<(String, String)> {
        self.ui.state().invoke_wifi_scan();
        self.wait_status("Scanning...");
        assert!(self.ui.state().get_wifi_busy());
        wifi_sta::emit(StationEvent::ScanDone);
        self.ui.run_pending();
        assert!(!self.ui.state().get_wifi_busy());
        let rows = self.ui.state().get_wifi_networks();
        rows.iter().map(|row| (row.ssid.into(), row.detail.into())).collect()
    }
    /// Types with the keypad in its mode for digits, which must be on.
    fn type_password(&self, text: &str) {
        for key in text.bytes() {
            // Key 0 to 8 are 1 to 9.
            self.ui.state().invoke_wifi_key((key - b'1').into());
            self.ui.run_pending();
            self.ui.advance_ms(2000);
        }
    }
    fn digits(&self) {
        while self.ui.state().get_wifi_keys().row_data(0).unwrap() != "1" {
            self.ui.state().invoke_wifi_mode();
        }
    }
}
#[test]
fn scan_choose_connect_save_and_leave() {
    let t = start();
    t.open(Screen::Wifi);
    assert_eq!(t.status(), "Scanning or connecting pauses your board radio. Back reconnects it.");
    assert!(comms_is_initialized());
    wifi_sta::with(|s| {
        s.records = vec![record("far", -80, false), record("near", -40, false), record("cafe", -60, true)]
    });
    let row = |a: &str, b: &str| (a.to_string(), b.to_string());
    assert_eq!(t.scan(), [row("near", "Lock -40"), row("cafe", "Open -60"), row("far", "Lock -80")]);
    assert_eq!(t.status(), "Choose a network");
    let state = t.ui.state();
    state.invoke_wifi_select(0);
    assert!(state.get_wifi_editing() && state.get_wifi_secret());
    assert_eq!(state.get_wifi_heading(), "PASSWORD");
    t.digits();
    t.type_password("1234567");
    state.invoke_wifi_done();
    assert!(state.get_show_confirm_dialog(), "7 characters are too few");
    state.invoke_confirm_dialog_accepted();
    t.type_password("8");
    assert_eq!((state.get_wifi_value().as_str(), state.get_wifi_masked_value().as_str()), ("12345678", "********"));
    state.invoke_wifi_done();
    assert!(!state.get_wifi_editing() && state.get_wifi_value().is_empty());
    t.wait_status("Connected. Network saved.");
    assert!(wifi_sta::with(|s| s.calls.contains(&Call::SetConfig("near".into(), "12345678".into()))));
    assert_eq!((get_wifi_ssid().as_str(), get_wifi_password().as_str()), ("near", "12345678"));
    assert_eq!(state.get_wifi_saved(), "near");
    assert!(wifi_is_auto_reconnect_enabled());
    t.wait_status("near\n192.168.4.23 | -50 dBm");
    // The connection comes back by itself.
    wifi_sta::set_link(false);
    wifi_sta::emit(StationEvent::Disconnected { reason: 8 });
    t.wait_status("Connection lost. Reconnecting...");
    t.wait_status("near\n192.168.4.23 | -50 dBm");
    state.invoke_wifi_back();
    t.ui.run_pending();
    assert_eq!((t.screen(), &*t.status()), (Screen::Wifi, "Restoring board connection..."));
    t.wait_restored(Screen::Menu);
}
#[test]
fn open_network_and_failed_join() {
    let t = start();
    save_wifi_ssid("old").unwrap();
    t.open(Screen::Wifi);
    wifi_sta::with(|s| s.records = vec![record("cafe", -60, true)]);
    t.scan();
    t.joins.set(Join::Refused);
    t.ui.state().invoke_wifi_select(0);
    assert_eq!(t.status(), "Connecting...");
    t.wait_dialog("Move closer or try another network.");
    assert_eq!(get_wifi_ssid(), "old");
    assert!(!t.ui.state().get_wifi_busy());
    t.joins.set(Join::Accepted);
    t.ui.state().invoke_wifi_select(0);
    t.wait_status("Connected. Network saved.");
    assert_eq!((get_wifi_ssid().as_str(), get_wifi_password().as_str()), ("cafe", ""));
    // A scan that fails.
    wifi_sta::with(|s| s.fail.push((Call::ScanStart, EspErr::FAIL)));
    t.ui.state().invoke_wifi_scan();
    t.wait_status("Scan failed. Try again.");
}
#[test]
fn wrong_password_shows_until_the_user_closes_it() {
    let t = start();
    save_wifi_ssid("home").unwrap();
    save_wifi_password("password").unwrap();
    t.open(Screen::Wifi);
    t.ui.state().invoke_wifi_connect_saved();
    t.wait_status("Connected. Network saved.");
    // The page now knows a connection. Its loss is no news after the failed join.
    t.joins.set(Join::WrongPassword);
    t.ui.state().invoke_wifi_connect_saved();
    t.wait_dialog("Check the password and try again.");
    assert_eq!((get_wifi_ssid().as_str(), get_wifi_password().as_str()), ("home", "password"));
    assert!(!t.ui.state().get_wifi_editing());
}
#[test]
fn wrong_password_can_be_corrected() {
    let t = start();
    t.open(Screen::Wifi);
    wifi_sta::with(|s| s.records = vec![record("near", -40, false)]);
    t.scan();
    let state = t.ui.state();
    state.invoke_wifi_select(0);
    t.digits();
    t.type_password("1234567");
    t.type_password("8");
    t.joins.set(Join::WrongPassword);
    state.invoke_wifi_done();
    t.wait("the dialog", |t| t.ui.state().get_show_confirm_dialog());
    state.invoke_confirm_dialog_accepted();
    assert!(!state.get_show_confirm_dialog() && state.get_wifi_editing() && state.get_wifi_secret());
    assert_eq!((state.get_wifi_heading().as_str(), state.get_wifi_value().as_str()), ("PASSWORD", "12345678"));
    t.digits();
    t.type_password("9");
    t.joins.set(Join::Accepted);
    state.invoke_wifi_done();
    t.wait_status("Connected. Network saved.");
    assert_eq!((get_wifi_ssid().as_str(), get_wifi_password().as_str()), ("near", "123456789"));
}
#[test]
fn password_rules() {
    let t = start();
    t.open(Screen::Wifi);
    let state = t.ui.state();
    state.invoke_wifi_manual();
    assert_eq!(state.get_wifi_heading(), "NETWORK NAME");
    state.invoke_wifi_done();
    assert!(state.get_show_confirm_dialog());
    assert_eq!(state.get_confirm_dialog_message(), "Enter a network name.");
    state.invoke_confirm_dialog_accepted();
    t.digits();
    t.type_password("5");
    state.invoke_wifi_done();
    assert_eq!(state.get_wifi_heading(), "PASSWORD");
    t.digits();
    for length in 1..=65 {
        t.type_password("9");
        if matches!(length, 1 | 7) {
            state.invoke_wifi_done();
            assert!(state.get_show_confirm_dialog(), "{length}");
            state.invoke_confirm_dialog_accepted();
        }
    }
    assert_eq!(state.get_wifi_value().len(), 64);
    state.invoke_wifi_done();
    // 64 hex digits are a key.
    t.wait_status("Connected. Network saved.");
    assert_eq!((get_wifi_ssid(), get_wifi_password()), ("5".into(), "9".repeat(64)));
}
#[test]
fn save_that_fails_never_mixes_two_networks() {
    let t = start();
    save_wifi_ssid("old").unwrap();
    save_wifi_password("old password").unwrap();
    t.open(Screen::Wifi);
    wifi_sta::with(|s| s.records = vec![record("cafe", -60, true)]);
    t.scan();
    nvs::fail_key(Some("wifi_password"), false);
    t.ui.state().invoke_wifi_select(0);
    t.wait_status("Connected, but saving failed.");
    assert_eq!(get_wifi_ssid(), "", "the old name must not stay with an unknown password");
    t.wait("note", |t| t.status() == "cafe\n192.168.4.23 | -50 dBm\nCould not save network");
}
#[test]
fn saved_network_connects_and_can_be_forgotten() {
    let t = start();
    save_wifi_ssid("home").unwrap();
    save_wifi_password("password").unwrap();
    t.open(Screen::Wifi);
    let state = t.ui.state();
    assert_eq!(state.get_wifi_saved(), "home");
    // The password of the saved network is filled in.
    wifi_sta::with(|s| s.records = vec![record("home", -60, false)]);
    t.scan();
    state.invoke_wifi_select(0);
    assert_eq!(state.get_wifi_value(), "password");
    state.invoke_wifi_cancel();
    assert!(!state.get_wifi_editing() && state.get_wifi_value().is_empty());
    state.invoke_wifi_connect_saved();
    t.wait_status("Connected. Network saved.");
    state.invoke_wifi_forget();
    assert!(state.get_show_confirm_dialog());
    state.invoke_confirm_dialog_accepted();
    t.wait("forgotten", |t| t.ui.state().get_wifi_saved().is_empty());
    assert_eq!((get_wifi_ssid().as_str(), get_wifi_password().as_str()), ("", ""));
}
#[test]
fn leaving_the_wifi_page_ends_a_scan_or_join() {
    let t = start();
    save_wifi_ssid("home").unwrap();
    t.open(Screen::Wifi);
    t.joins.set(Join::Ignored);
    t.ui.state().invoke_wifi_connect_saved();
    t.ui.advance_ms(3000);
    assert_eq!((&*t.status(), wifi_get_connection_state()), ("Connecting...", WifiState::Connecting));
    t.ui.state().invoke_wifi_back();
    assert!(t.wait("stop", |_| !wifi_is_initialized()) <= 200);
    t.wait_restored(Screen::Menu);
    // A scan is waited for.
    t.open(Screen::Wifi);
    t.ui.state().invoke_wifi_scan();
    t.wait_status("Scanning...");
    t.ui.state().invoke_wifi_back();
    t.ui.advance_ms(100);
    assert_eq!(t.screen(), Screen::Wifi);
    wifi_sta::emit(StationEvent::ScanDone);
    t.wait_restored(Screen::Menu);
}

// ---- Pets screen ------------------------------------------------------------------------

/// Each animation has one color, whose red is `red` + the number of the animation.
fn pet(red: u8) -> Vec<u8> {
    test_file(|animation, _| red + animation as u8)
}
fn install(red: u8) {
    exec::block_on(pet_install("Cat".into(), "cat".into(), &pet(red))).unwrap();
}
/// Three pages. The pet on page n has the red 10 * n. A search for "two" finds only the second one.
fn pets(request: &str) -> Vec<u8> {
    if let Some(rest) = request.strip_prefix("GET /pets/catalog?page=") {
        let (page, pages) = match rest.split_once("&pageSize=1&q=").unwrap().1.split(' ').next().unwrap() {
            "" => (&rest[..1], 3),
            "two" => ("2", 1),
            _ => return b"HTTP/1.1 404 Not Found\r\nContent-Length: 2\r\n\r\n{}".to_vec(),
        };
        return https::ok(format!(r#"{{"pages":{pages},"pets":[{{"id":"{page}","name":"Pet {page}"}}]}}"#).as_bytes());
    }
    let page = request.split_once(".png").unwrap().0.bytes().last().unwrap() - b'0';
    https::ok(&pet(10 * page))
}
fn format_files() {
    game_command(&["game", "format", "ERASE_LITTLEFS"]).unwrap();
}
impl Test {
    fn pets(self) -> Test {
        format_files();
        save_wifi_ssid("home").unwrap();
        *self.server.borrow_mut() = Rc::new(pets);
        self.open(Screen::Pets);
        self
    }
    /// Status, text of the button and whether it is on.
    fn pets_state(&self) -> (String, String, bool) {
        let state = self.ui.state();
        (state.get_pets_status().into(), state.get_pets_button().into(), state.get_pets_button_enabled())
    }
    /// The red of the pet on the page.
    fn pet(&self) -> Option<u8> {
        self.ui.state().get_pet_image().to_rgba8().map(|pixels| pixels.as_bytes()[0])
    }
    fn press_pets(&self) {
        self.ui.state().invoke_pets_primary();
        self.ui.run_pending();
    }
    #[track_caller]
    fn wait_pet(&self, page: u8) {
        self.wait_pet_of(page, page, 3);
    }
    /// This pet on this page of so many.
    #[track_caller]
    fn wait_pet_of(&self, pet: u8, page: u8, pages: i32) {
        self.wait("pet", |t| t.pets_state() == (String::new(), "Apply".into(), true) && !ui_processing_active());
        let state = self.ui.state();
        assert_eq!(
            (state.get_pets_page(), state.get_pets_pages(), state.get_pets_progress()),
            (page.into(), pages, -1)
        );
        assert_eq!(state.get_pets_name(), format!("Pet {pet}"));
        for animation in [8, 0] {
            state.set_pets_animation(animation.into());
            self.ui.advance_ms(100);
            assert_eq!(self.pet(), Some(10 * pet + animation));
        }
    }
}
#[test]
fn browse_apply_hide_and_leave() {
    let t = start().pets();
    let state = t.ui.state();
    assert_eq!(t.pets_state(), ("Browsing pauses the board link.".into(), "Browse".into(), true));
    assert!(comms_is_initialized() && state.get_pet_name().is_empty());
    t.press_pets();
    assert_eq!(t.pets_state(), ("Loading...".into(), "Apply".into(), false));
    assert_eq!(state.get_pets_progress(), 0);
    t.wait_pet(1);
    // Looking at a pet installs nothing.
    state.invoke_pets_browse(2);
    t.wait_pet(2);
    assert!(state.get_pet_name().is_empty() && pet_installed().is_none());
    t.press_pets();
    t.wait("install", |_| !ui_processing_active());
    let installed = ("On the main screen".into(), "Installed".into(), false);
    assert_eq!(t.pets_state(), installed);
    assert_eq!((state.get_pet_name().as_str(), state.get_pet_enabled()), ("Pet 2", true));
    // Another one in the gallery is not the installed one.
    state.invoke_pets_browse(3);
    t.wait_pet(3);
    state.invoke_pets_browse(2);
    t.wait("installed pet", |t| t.pets_state() == installed);
    state.invoke_pets_back();
    t.wait_restored(Screen::Extras);
    // It had no room in memory while the gallery was open.
    t.wait("installed pet", |t| t.pet() == Some(20));
    // Without a network.
    t.open(Screen::Pets);
    for (enabled, shown) in [(false, None), (true, Some(20))] {
        state.invoke_pets_toggle();
        t.wait("toggle", |_| !ui_processing_active());
        t.ui.advance_ms(100);
        assert_eq!((state.get_pet_enabled(), t.pet()), (enabled, shown));
        assert_eq!(pet_installed().unwrap().enabled, enabled);
    }
    assert!(comms_is_initialized());
    state.invoke_pets_back();
    t.ui.run_pending();
    assert_eq!(t.screen(), Screen::Extras);
}
#[test]
fn the_installed_pet_is_there_after_a_start() {
    let t = start_with(|| {
        format_files();
        install(70);
    });
    t.wait("start", |t| t.ui.state().get_pet_enabled());
    let state = t.ui.state();
    assert_eq!((state.get_pet_name().as_str(), t.pet()), ("Cat", Some(70)));
}
#[test]
fn fast_turns_load_only_the_last_page() {
    let t = start().pets();
    let requests = Rc::new(RefCell::new(Vec::new()));
    let log = requests.clone();
    *t.server.borrow_mut() = Rc::new(move |request| {
        log.borrow_mut().push(request.lines().next().unwrap().to_string());
        pets(request)
    });
    t.press_pets();
    t.wait_pet(1);
    requests.borrow_mut().clear();
    for page in [2, 3, 2, 3] {
        t.ui.state().invoke_pets_browse(page);
        t.ui.advance_ms(50);
    }
    t.wait_pet(3);
    let picture = format!("GET /pets/{}/3.png HTTP/1.1", PET_FRAME.0);
    assert_eq!(*requests.borrow(), ["GET /pets/catalog?page=3&pageSize=1&q= HTTP/1.1", &picture]);
    // One that is loading already stops, and its rest is not shown.
    t.ui.state().invoke_pets_browse(1);
    t.wait("name", |t| t.ui.state().get_pets_name() == "Pet 1");
    t.ui.state().invoke_pets_browse(2);
    t.wait_pet(2);
}
#[test]
fn search_in_the_gallery() {
    let t = start().pets();
    let state = t.ui.state();
    let find = |keys: &[(i32, u32)], shown: &str| {
        state.invoke_pets_find();
        assert!(state.get_wifi_editing());
        for (key, presses) in keys {
            for _ in 0..*presses {
                state.invoke_wifi_key(*key);
            }
            t.ui.advance_ms(1100);
        }
        assert_eq!(state.get_wifi_value(), shown);
        state.invoke_wifi_done();
        assert!(!state.get_wifi_editing());
    };
    t.press_pets();
    t.wait_pet(1);
    state.invoke_pets_browse(3);
    t.wait_pet(3);
    find(&[(6, 2), (7, 2), (4, 3)], "two");
    assert_eq!((state.get_pets_search().as_str(), state.get_pets_pages()), ("two", 0));
    t.wait_pet_of(2, 1, 1);
    // The same again loads nothing, and neither does Back on the keyboard.
    find(&[], "two");
    state.invoke_pets_find();
    state.invoke_wifi_key(11);
    state.invoke_wifi_cancel();
    assert_eq!((t.pets_state().1.as_str(), state.get_pets_search().as_str()), ("Apply", "two"));
    find(&[(11, 1)], "tw");
    t.wait("no pets", |t| t.pets_state() == ("No pets found.".into(), "Show all".into(), true));
    t.press_pets();
    t.wait_pet(1);
    assert_eq!(state.get_pets_search(), "");
    // The next visit starts without a search.
    find(&[(6, 2), (7, 2), (4, 3)], "two");
    t.wait_pet_of(2, 1, 1);
    t.press_pets();
    t.wait("the found pet is installed", |t| t.pets_state().1 == "Installed" && !ui_processing_active());
    assert_eq!(pet_installed().unwrap().name, "Pet 2");
    state.invoke_pets_back();
    t.wait_restored(Screen::Extras);
    t.open(Screen::Pets);
    t.press_pets();
    t.wait_pet(1);
}
#[test]
fn a_failed_download_keeps_the_installed_pet_and_can_be_repeated() {
    let t = start().pets();
    install(70);
    *t.server.borrow_mut() = Rc::new(|request| {
        let mut answer = pets(request);
        // The pixels end too early.
        if answer.len() > 1000 {
            answer = https::ok(&pet(10)[..pet(10).len() / 2]);
        }
        answer
    });
    t.press_pets();
    t.wait("failure", |t| t.pets_state() == ("Could not load this pet.".into(), "Retry".into(), true));
    assert_eq!(t.pet(), None);
    assert_eq!(pet_installed().unwrap().name, "Cat");
    *t.server.borrow_mut() = Rc::new(pets);
    t.press_pets();
    t.wait_pet(1);
    // The flash is full or broken.
    flash::fail_after(Some(5));
    t.press_pets();
    t.wait("failure", |_| !ui_processing_active());
    assert_eq!(t.ui.state().get_operation_error(), "The operation could not finish. Please try again.");
    assert_eq!(pet_installed().unwrap().name, "Cat");
    // Another try has the whole file.
    flash::fail_after(None);
    t.ui.state().set_operation_error("".into());
    t.press_pets();
    t.wait("second try", |_| !ui_processing_active());
    assert_eq!(pet_installed().unwrap().name, "Pet 1");
    assert!(pet_picture(&pet_installed().unwrap()).is_ok());
}
#[test]
fn leaving_the_gallery_while_it_loads() {
    let t = start().pets();
    // While Wi-Fi starts.
    t.press_pets();
    assert!(pets_screen_prepare_exit(Screen::Extras as i32));
    t.wait_restored(Screen::Extras);
    // While it connects.
    t.open(Screen::Pets);
    t.joins.set(Join::Ignored);
    t.press_pets();
    t.wait("connect", |_| wifi_get_connection_state() == WifiState::Connecting && !ui_processing_active());
    t.ui.state().invoke_pets_back();
    t.wait_restored(Screen::Extras);
    // While the pixels arrive.
    t.joins.set(Join::Accepted);
    t.open(Screen::Pets);
    t.press_pets();
    t.wait("name", |t| t.ui.state().get_pets_name() == "Pet 1");
    assert!(pets_screen_prepare_exit(Screen::Extras as i32));
    t.wait_restored(Screen::Extras);
    assert_eq!(t.pet(), None);
    t.open(Screen::Pets);
    assert_eq!(t.pets_state().1, "Browse");
}
#[test]
fn gallery_without_wifi() {
    let t = start();
    t.open(Screen::Pets);
    assert_eq!(t.pets_state(), ("The gallery needs Wi-Fi.".into(), "Set up".into(), true));
    t.press_pets();
    assert_eq!(t.screen(), Screen::Wifi);
    save_wifi_ssid("home").unwrap();
    *t.server.borrow_mut() = Rc::new(pets);
    t.ui.state().invoke_wifi_back();
    t.ui.run_pending();
    assert_eq!((t.screen(), t.pets_state().1.as_str()), (Screen::Pets, "Browse"));
    t.press_pets();
    t.wait_pet(1);
    t.ui.state().invoke_pets_back();
    t.wait_restored(Screen::Extras);
    // The Wi-Fi driver does not start, and neither does the old link at first.
    let fail = [(wifi_core::Call::Start, EspErr::NO_MEM), (wifi_core::Call::Init, EspErr::NO_MEM)];
    wifi_core::with(|s| s.fail.extend(fail));
    t.open(Screen::Pets);
    t.press_pets();
    t.wait("failure", |t| t.pets_state().0 == "Could not start Wi-Fi. Back restores the board radio.");
    t.wait("overlay", |_| !ui_processing_active());
    t.press_pets();
    assert!(!ui_processing_active());
    t.ui.state().invoke_pets_back();
    t.wait("failure", |t| {
        t.pets_state().0 == "Could not restore board radio. Back retries." && !ui_processing_active()
    });
    wifi_core::with(|s| s.fail.clear());
    t.ui.state().invoke_pets_back();
    t.wait_restored(Screen::Extras);
}
