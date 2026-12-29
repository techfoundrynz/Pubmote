//! The Wi-Fi station of the updater. The decisions are in
//! `pm_core::wifi`; [`wifi_task`] talks to the driver.
//!
//! The functions with `async` wait for the task. Dropping a join cancels it at
//! once.
use crate::ip;
use alloc::vec::Vec;
use core::{ffi::CStr, future::pending, net::Ipv4Addr};
use embassy_futures::select::{Either3, select3};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use embassy_time::{Duration, Timer};
use pm_core::wifi::{
    AccessPoint, Action, MAX_RETRIES, MAX_SCAN_RECORDS, Note, Operation, RECONNECT_DELAY_MS, Wifi, WifiError,
    merge_networks,
};
pub use pm_core::wifi::{WifiNetwork, WifiState};
use pm_hal::{
    EspErr, EspResult, Pool, StationEvent, exec, heap, loge, logi, logw,
    sync::{Critical, Mutex},
    time::{delay_ticks, now_ms},
    wifi_core, wifi_sta,
};

const TAG: &CStr = c"PUBMOTE-WIFI";
/// About 14 dBm, a balance of range and power.
const TX_POWER_QUARTER_DBM: i8 = 52;

/// A result and the number of the request it belongs to. Nobody may have waited for the last one.
type Reply<T> = Signal<CriticalSectionRawMutex, (u32, EspResult<T>)>;

static WIFI: Mutex<Wifi> = Mutex::new(Wifi::new());
/// There is something to do for the task.
static KICK: Signal<CriticalSectionRawMutex, ()> = Signal::new();
static SCANNED: Reply<Vec<WifiNetwork>> = Signal::new();
static JOINED: Reply<()> = Signal::new();
static POWERED: Reply<()> = Signal::new();
/// The driver was up at least once.
static FIRST_START: Signal<CriticalSectionRawMutex, ()> = Signal::new();
static ADDRESS: Critical<Option<Ipv4Addr>> = Critical::new(None);

fn code(error: WifiError) -> EspErr {
    match error {
        WifiError::NotInit => EspErr::WIFI_NOT_INIT,
        WifiError::Busy => EspErr::INVALID_STATE,
        WifiError::Timeout => EspErr::TIMEOUT,
        WifiError::ScanTimeout => EspErr::WIFI_TIMEOUT,
        WifiError::InvalidArg => EspErr::INVALID_ARG,
        WifiError::Refused => EspErr::FAIL,
        WifiError::WrongPassword => EspErr::WIFI_PASSWORD,
        WifiError::Driver(code) => EspErr(code),
    }
}
fn driver_error(error: EspErr) -> WifiError {
    WifiError::Driver(error.0)
}
/// Changes the state machine and lets the task run what follows from it.
fn change<R>(f: impl FnOnce(&mut Wifi, i64) -> R) -> R {
    let result = f(&mut WIFI.lock(), now_ms());
    KICK.signal(());
    result
}
async fn reply<T>(signal: &Reply<T>, id: u32) -> EspResult<T> {
    loop {
        let (done, result) = signal.wait().await;
        if done == id {
            return result;
        }
    }
}

/// Starts the station. ESP-NOW and BLE must have released the radio.
pub async fn wifi_init() -> EspResult {
    match change(|wifi, _| wifi.start()).map_err(code)? {
        None => {
            logw!(TAG, "WiFi already initialized");
            Ok(())
        }
        Some(id) => reply(&POWERED, id).await,
    }
}
/// Frees the driver, so that the board link gets the radio and its memory back.
pub async fn wifi_uninit() -> EspResult {
    logi!(TAG, "Uninitializing WiFi");
    match change(Wifi::stop).map_err(code)? {
        None => Ok(()),
        Some(id) => reply(&POWERED, id).await,
    }
}
/// One entry per visible network name. `INVALID_STATE` while a join is under way.
pub async fn wifi_scan_networks() -> EspResult<Vec<WifiNetwork>> {
    logi!(TAG, "Starting WiFi scan");
    let id = change(Wifi::scan).map_err(code)?;
    // Free an old result that nobody has read.
    SCANNED.reset();
    reply(&SCANNED, id).await
}
/// Joins a network and waits for an address, 30 s at most. An empty password means an open network. When this
/// future is dropped, the join ends, and so does a connection that it has just made.
pub async fn wifi_connect_to_network(ssid: &str, password: &str) -> EspResult {
    struct Cancel(u32);
    impl Drop for Cancel {
        fn drop(&mut self) {
            change(|wifi, now| wifi.cancel_join(self.0, now));
        }
    }
    let cancel = Cancel(change(|wifi, now| wifi.join(ssid, password, now)).map_err(code)?);
    let result = reply(&JOINED, cancel.0).await;
    core::mem::forget(cancel);
    result
}
/// Also forgets the network, so there is no reconnect.
pub fn wifi_disconnect() -> EspResult {
    logi!(TAG, "Disconnecting from WiFi");
    change(|wifi, _| wifi.disconnect());
    wifi_sta::disconnect().inspect_err(|error| loge!(TAG, "WiFi disconnect failed: {error}"))?;
    logi!(TAG, "WiFi disconnected");
    Ok(())
}
pub fn wifi_get_connection_state() -> WifiState {
    WIFI.lock().state()
}
pub fn wifi_get_connection_state_string() -> &'static str {
    wifi_get_connection_state().name()
}
pub fn wifi_set_auto_reconnect(enable: bool) {
    change(|wifi, _| wifi.set_auto_reconnect(enable));
    logi!(TAG, "Auto-reconnect {}", if enable { "enabled" } else { "disabled" });
}
pub fn wifi_is_auto_reconnect_enabled() -> bool {
    WIFI.lock().auto_reconnect()
}
pub fn wifi_is_initialized() -> bool {
    WIFI.lock().is_up()
}
/// 0 while not connected.
pub fn wifi_get_rssi() -> i8 {
    if !wifi_is_initialized() {
        return 0;
    }
    wifi_sta::rssi().unwrap_or(0)
}
/// The last address from DHCP. Only valid while connected.
pub fn wifi_get_ip() -> Option<Ipv4Addr> {
    ADDRESS.get()
}

/// Owns the driver of the station. Runs on `System` for good.
pub async fn wifi_task() {
    let mut events = None;
    loop {
        while let Some(action) = next_action() {
            run(action, &mut events).await;
        }
        let deadline = WIFI.lock().deadline();
        let event = async {
            match &mut events {
                Some(events) => wifi_sta::Events::next(events).await,
                None => pending().await,
            }
        };
        let timer = async {
            match deadline {
                Some(at) => Timer::after(Duration::from_millis((at - now_ms()).max(0) as u64)).await,
                None => pending().await,
            }
        };
        match select3(KICK.wait(), event, timer).await {
            Either3::First(()) => {}
            Either3::Second(StationEvent::Disconnected { reason }) => {
                logi!(TAG, "Disconnected from WiFi (reason: {reason})");
                change(|wifi, now| wifi.lost(reason, now));
            }
            Either3::Second(StationEvent::ScanDone) => change(Wifi::scan_done),
            Either3::Third(()) => change(Wifi::tick),
        }
    }
}
/// Moves the packets of the station. Runs on `System` for good.
pub async fn net_driver_task() {
    // The hardware address is only known after that.
    FIRST_START.wait().await;
    let Some(interface) = wifi_sta::interface() else { return };
    ip::drive(interface).await;
}
/// The connections and the address. Runs on `System` for good, next to [`net_driver_task`].
pub async fn net_task() {
    ip::serve(got_ip).await;
}
fn got_ip(address: Ipv4Addr) {
    ADDRESS.set(Some(address));
    // Before the state changes, which can already start the next step.
    logi!(TAG, "Connected! Got IP:{address}");
    change(Wifi::got_ip);
}
fn next_action() -> Option<Action> {
    WIFI.lock().next_action()
}

async fn run(action: Action, events: &mut Option<wifi_sta::Events>) {
    match action {
        Action::PowerUp(id) => {
            logi!(TAG, "Initializing WiFi station mode after ESP-NOW");
            // ESP-NOW may still clean up.
            delay_ticks(100).await;
            let mut result = exec::on_worker(power_up).await;
            if result.is_ok() {
                match wifi_sta::events() {
                    Ok(new) => *events = Some(new),
                    Err(error) => {
                        loge!(TAG, "Failed to register WiFi event handler: {error}");
                        exec::on_worker(stop_after_error).await;
                        result = Err(error);
                    }
                }
            }
            if result.is_ok() {
                logi!(TAG, "WiFi station initialization completed after ESP-NOW transition");
                FIRST_START.signal(());
            }
            change(|wifi, now| wifi.started(id, result.map_err(driver_error), now));
        }
        Action::PowerDown(id) => {
            *events = None;
            let result = exec::on_worker(power_down).await;
            match result {
                Ok(()) => logi!(TAG, "WiFi uninitialized"),
                // It may still run, and the next try must see its events.
                Err(_) => *events = wifi_sta::events().ok(),
            }
            change(|wifi, now| wifi.stopped(id, result.map_err(driver_error), now));
        }
        Action::StartScan => {
            if let Err(error) = wifi_sta::scan_start() {
                loge!(TAG, "WiFi scan start failed: {error}");
                change(|wifi, now| wifi.scan_failed(driver_error(error), now));
            }
        }
        Action::StopScan => {
            let _ = wifi_sta::scan_stop(); // none may run
        }
        Action::ReadScan(id) => {
            let result = wifi_sta::scan_records(MAX_SCAN_RECORDS).map(|records| {
                let found = records.iter().map(|r| AccessPoint {
                    ssid: r.ssid.split(|&byte| byte == 0).next().unwrap_or_default(),
                    rssi: r.rssi,
                    open: r.open,
                });
                let networks = merge_networks(found);
                log_networks(records.len(), &networks);
                networks
            });
            let _ = wifi_sta::clear_ap_list();
            SCANNED.signal((id, result));
        }
        Action::ClearScan => {
            let _ = wifi_sta::clear_ap_list();
        }
        Action::Join { ssid, password } => {
            logi!(TAG, "Connecting to WiFi network: {ssid}");
            ip::new_link();
            let result = wifi_sta::set_config(&ssid, &password)
                .inspect_err(|error| loge!(TAG, "Failed to set WiFi config: {error}"))
                .and_then(|()| wifi_sta::connect().inspect_err(|error| loge!(TAG, "WiFi connect failed: {error}")));
            if let Err(error) = result {
                change(|wifi, now| wifi.join_failed(driver_error(error), now));
            }
        }
        Action::Retry(count) => {
            let _ = wifi_sta::connect(); // an error only matters for the first try
            logi!(TAG, "Retry {count}/{MAX_RETRIES} to connect to the AP");
        }
        Action::Reconnect { ssid } => {
            logi!(TAG, "Attempting automatic reconnection to: {ssid}");
            ip::new_link();
            let _ = wifi_sta::connect();
        }
        Action::Disconnect => {
            let _ = wifi_sta::disconnect();
        }
        Action::Done(operation, id, result) => {
            let result = result.map_err(code);
            match operation {
                Operation::Join => JOINED.signal((id, result)),
                Operation::Power => POWERED.signal((id, result)),
                // A scan that worked is answered in `ReadScan`.
                Operation::Scan => SCANNED.signal((id, result.map(|()| Vec::new()))),
            }
        }
        Action::Note(note) => match note {
            Note::ConnectionLost => {
                logi!(TAG, "Connection lost, will attempt reconnection in {RECONNECT_DELAY_MS} ms");
            }
            Note::GaveUp { will_retry } => {
                loge!(TAG, "Failed to connect after {MAX_RETRIES} attempts");
                if will_retry {
                    logi!(TAG, "Will retry connection in {RECONNECT_DELAY_MS} ms");
                }
            }
            Note::InvalidCredentials => loge!(TAG, "SSID cannot be NULL"),
            Note::Joined { ssid } => logi!(TAG, "Successfully connected to WiFi network: {ssid}"),
            Note::JoinFailed { ssid } => loge!(TAG, "Failed to connect to WiFi network: {ssid}"),
            Note::JoinTimedOut => loge!(TAG, "Unexpected event or connection timeout"),
            Note::JoinCancelled => logw!(TAG, "WiFi connection cancelled"),
        },
    }
}
fn log_networks(records: usize, networks: &[WifiNetwork]) {
    if records == 0 {
        logi!(TAG, "No access points found");
        return;
    }
    logi!(TAG, "Found {records} access points:");
    logi!(TAG, "               SSID              | RSSI | Protected");
    logi!(TAG, "----------------------------------------------------");
    for WifiNetwork { ssid, rssi, password_protected } in networks {
        logi!(TAG, "{ssid:>32} | {rssi:4} | {}", if *password_protected { "Yes" } else { "No" });
    }
}

fn log_with_heap(text: &str, error: EspErr) {
    let (free, largest) = (heap::free_size(Pool::Internal), heap::largest_block(Pool::Internal));
    loge!(TAG, "{text}: {error} (free internal: {free}, largest block: {largest})");
}
/// The driver part of `wifi_init`.
fn power_up() -> EspResult {
    // ESP-NOW may have left the driver up.
    if !wifi_core::is_init() {
        wifi_core::init().inspect_err(|error| log_with_heap("Failed to initialize WiFi", *error))?;
    }
    let started = wifi_core::set_mode_sta()
        .inspect_err(|error| loge!(TAG, "Failed to set WiFi mode: {error}"))
        .and_then(|()| wifi_core::start().inspect_err(|error| log_with_heap("Failed to start WiFi", *error)));
    if started.is_err() {
        stop_after_error();
        return started;
    }
    logi!(TAG, "WiFi station started");
    let _ = wifi_core::set_ps_none();
    let _ = wifi_core::set_max_tx_power(TX_POWER_QUARTER_DBM);
    Ok(())
}
fn stop_after_error() {
    let _ = wifi_core::stop();
    let _ = wifi_core::deinit();
}
/// The driver part of `wifi_uninit`.
fn power_down() -> EspResult {
    match wifi_core::stop() {
        Ok(()) | Err(EspErr::WIFI_NOT_STARTED | EspErr::WIFI_NOT_INIT) => {}
        Err(error) => {
            loge!(TAG, "WiFi stop failed: {error}");
            return Err(error);
        }
    }
    match wifi_core::deinit() {
        Ok(()) | Err(EspErr::WIFI_NOT_INIT) => Ok(()),
        Err(error) => {
            loge!(TAG, "WiFi deinit failed: {error}");
            Err(error)
        }
    }
}

#[doc(hidden)]
pub fn reset() {
    *WIFI.lock() = Wifi::new();
    ADDRESS.set(None);
    KICK.reset();
    FIRST_START.reset();
    SCANNED.reset();
    JOINED.reset();
    POWERED.reset();
    ip::reset();
}
