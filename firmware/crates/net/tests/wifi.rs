//! The Wi-Fi station on the fake driver, with a router behind it.
#[path = "common/router.rs"]
mod router;

use pm_hal::fake::{exec, log, wifi_core, wifi_sta};
use pm_hal::{ApRecord, EspErr, EspResult, StationEvent, time::now_ms};
use pm_net::wifi::*;
use std::cell::RefCell;
use std::rc::Rc;
use wifi_sta::Call;

const BUSY: EspErr = EspErr::INVALID_STATE;

struct Test {
    seen: Rc<RefCell<router::Seen>>,
    _guard: pm_hal::fake::Guard,
}
/// Starts the station like the radio session does.
fn started() -> Test {
    let _guard = pm_hal::fake::start();
    pm_net::wifi::reset();
    let (_, seen) = router::start();
    exec::spawn(wifi_task());
    exec::spawn(net_driver_task());
    exec::spawn(net_task());
    assert!(!wifi_is_initialized());
    assert_eq!(exec::block_on(wifi_init()), Ok(()));
    assert!(wifi_is_initialized());
    Test { seen, _guard }
}
/// Runs a request in the background. The result comes later.
struct Pending<T>(Rc<RefCell<Option<EspResult<T>>>>, i64);
fn begin<T: 'static>(request: impl Future<Output = EspResult<T>> + 'static) -> Pending<T> {
    let result = Rc::new(RefCell::new(None));
    let slot = result.clone();
    exec::spawn(async move {
        let done = request.await;
        *slot.borrow_mut() = Some(done);
    });
    exec::run_until_idle();
    Pending(result, now_ms())
}
impl<T> Pending<T> {
    fn waits(&self) -> bool {
        self.0.borrow().is_none()
    }
    #[track_caller]
    fn result(self) -> EspResult<T> {
        exec::run_until_idle();
        self.0.take().expect("the request still waits")
    }
    /// Runs until the result is there, and tells how long that took.
    fn after(self) -> (EspResult<T>, i64) {
        while self.waits() {
            exec::run_for_ms(1);
            assert!(now_ms() - self.1 < 100_000);
        }
        let time = now_ms() - self.1;
        (self.result(), time)
    }
}
fn count(call: &Call) -> usize {
    wifi_sta::with(|s| s.calls.iter().filter(|c| *c == call).count())
}
fn calls() -> Vec<Call> {
    wifi_sta::with(|s| core::mem::take(&mut s.calls))
}
fn fail(call: Call, error: EspErr) {
    wifi_sta::with(|s| s.fail.push((call, error)));
}
fn emit(event: StationEvent) {
    wifi_sta::emit(event);
    exec::run_until_idle();
}
fn refuse() {
    emit(StationEvent::Disconnected { reason: 201 });
}
fn drop_connection() {
    wifi_sta::set_link(false);
    emit(StationEvent::Disconnected { reason: 8 });
}
/// The access point accepts, and DHCP gives an address.
fn accept() {
    wifi_sta::set_link(true);
    exec::run_for_ms(1000);
}
fn record(ssid: &str, rssi: i8, open: bool) -> ApRecord {
    let mut name = [0; 33];
    name[..ssid.len()].copy_from_slice(ssid.as_bytes());
    ApRecord { ssid: name, rssi, open }
}
fn network(ssid: &str, rssi: i32, password_protected: bool) -> WifiNetwork {
    WifiNetwork { ssid: ssid.into(), rssi, password_protected }
}
/// How many times the station has asked for a new address and got it.
fn addresses(t: &Test) -> usize {
    let mut messages = t.seen.borrow().dhcp.clone();
    // smoltcp may send its first question twice when the link comes up.
    messages.dedup();
    assert!(messages.chunks(2).all(|exchange| exchange == [1, 3]), "{messages:?}");
    messages.len() / 2
}
fn has_log(text: &str) -> bool {
    log::lines().iter().any(|l| l.contains(text))
}
fn joined(ssid: &'static str) {
    let join = begin(wifi_connect_to_network(ssid, "password"));
    accept();
    assert_eq!(join.result(), Ok(()));
    assert_eq!(wifi_get_connection_state(), WifiState::Connected);
}

// ---- Scan ---------------------------------------------------------------------

#[test]
fn scan_merges_access_points_with_one_name() {
    let _t = started();
    wifi_sta::with(|s| {
        s.records = vec![
            record("mesh", -40, true),
            record("mesh", -30, false),
            record("", -50, false),
            record("other", -60, true),
        ]
    });
    let scan = begin(wifi_scan_networks());
    assert!(scan.waits());
    emit(StationEvent::ScanDone);
    assert_eq!(scan.result(), Ok(vec![network("mesh", -30, true), network("other", -60, false)]));
    assert_eq!(calls(), [Call::ScanStart, Call::ScanRecords(40), Call::ClearApList]);
    assert!(has_log("Found 4 access points:"));
    assert!(has_log("                            mesh |  -30 | Yes"));
}
#[test]
fn scan_takes_40_records_at_most() {
    let _t = started();
    wifi_sta::with(|s| s.records = (0..80).map(|i| record(&format!("ap{i}"), -30, false)).collect());
    let scan = begin(wifi_scan_networks());
    emit(StationEvent::ScanDone);
    assert_eq!(scan.result().unwrap().len(), 40);
}
#[test]
fn scan_without_networks() {
    let _t = started();
    let scan = begin(wifi_scan_networks());
    emit(StationEvent::ScanDone);
    assert_eq!(scan.result(), Ok(vec![]));
    assert_eq!(count(&Call::ClearApList), 1);
    assert!(has_log("No access points found"));
}
#[test]
fn failed_scans_free_the_list_and_the_radio() {
    let _t = started();
    for (call, error) in [(Call::ScanRecords(40), EspErr::NO_MEM), (Call::ScanStart, EspErr::WIFI_STATE)] {
        fail(call, error);
        let scan = begin(wifi_scan_networks());
        emit(StationEvent::ScanDone);
        assert_eq!(scan.result(), Err(error));
        assert_eq!(count(&Call::ClearApList), 1);
        wifi_sta::with(|s| (s.fail.clear(), s.calls.clear()));
        let scan = begin(wifi_scan_networks());
        emit(StationEvent::ScanDone);
        assert_eq!(scan.result(), Ok(vec![]));
        calls();
    }
}
#[test]
fn lost_scan_ends_after_20_s() {
    let _t = started();
    assert_eq!(begin(wifi_scan_networks()).after(), (Err(EspErr::WIFI_TIMEOUT), 20_000));
    assert_eq!(calls(), [Call::ScanStart, Call::ScanStop, Call::ClearApList]);
}
#[test]
fn one_scan_at_a_time() {
    let _t = started();
    let scan = begin(wifi_scan_networks());
    assert_eq!(begin(wifi_scan_networks()).result(), Err(BUSY));
    emit(StationEvent::ScanDone);
    assert!(scan.result().is_ok());
}
#[test]
fn dropped_scan_result_does_not_reach_the_next_one() {
    let _t = started();
    wifi_sta::with(|s| s.records = vec![record("old", -30, false)]);
    exec::block_on(async {
        let scan = Box::pin(wifi_scan_networks());
        let _ = embassy_futures::select::select(scan, embassy_time::Timer::after_millis(5)).await;
    });
    // It still has the radio.
    assert_eq!(begin(wifi_scan_networks()).result(), Err(BUSY));
    emit(StationEvent::ScanDone);
    wifi_sta::with(|s| s.records = vec![record("new", -30, false)]);
    let scan = begin(wifi_scan_networks());
    assert!(scan.waits());
    emit(StationEvent::ScanDone);
    assert_eq!(scan.result().unwrap()[0].ssid, "new");
}

// ---- Join ---------------------------------------------------------------------

#[test]
fn join_ends_with_an_address() {
    let t = started();
    let join = begin(wifi_connect_to_network("ap", "password"));
    assert_eq!(calls(), [Call::SetConfig("ap".into(), "password".into()), Call::Connect]);
    assert_eq!(wifi_get_connection_state_string(), "CONNECTING");
    exec::run_for_ms(3000);
    assert!(join.waits());
    accept();
    assert_eq!(join.result(), Ok(()));
    assert_eq!(wifi_get_connection_state_string(), "CONNECTED");
    assert_eq!(wifi_get_ip(), Some(router::STATION));
    assert!(has_log("Connected! Got IP:192.168.4.23"));
    assert_eq!(addresses(&t), 1);
    assert_eq!(t.seen.borrow().host_name, "espressif");
}
#[test]
fn second_join_asks_for_a_new_address() {
    let t = started();
    joined("one");
    // The stack does not see that the link was down in between.
    joined("two");
    assert_eq!(addresses(&t), 2);
}
#[test]
fn join_stops_a_running_scan() {
    let _t = started();
    let scan = begin(wifi_scan_networks());
    let join = begin(wifi_connect_to_network("ap", "password"));
    assert_eq!(calls(), [Call::ScanStart, Call::ScanStop]);
    exec::run_for_ms(25);
    assert_eq!(calls(), [Call::ScanStop, Call::ScanStop]);
    assert_eq!(begin(wifi_scan_networks()).result(), Err(BUSY));
    emit(StationEvent::ScanDone);
    assert_eq!(scan.result(), Err(BUSY));
    assert_eq!(calls(), [Call::ClearApList, Call::SetConfig("ap".into(), "password".into()), Call::Connect]);
    accept();
    assert_eq!(join.result(), Ok(()));
}
#[test]
fn join_waits_one_second_for_the_radio() {
    let _t = started();
    let scan = begin(wifi_scan_networks());
    assert_eq!(begin(wifi_connect_to_network("ap", "password")).after(), (Err(EspErr::TIMEOUT), 1000));
    assert_eq!(count(&Call::ScanStop), 100);
    assert_eq!(count(&Call::Disconnect), 0);
    emit(StationEvent::ScanDone);
    assert!(scan.result().is_ok());
}
#[test]
fn one_join_at_a_time() {
    let _t = started();
    let join = begin(wifi_connect_to_network("ap", "password"));
    assert_eq!(begin(wifi_connect_to_network("ap", "password")).result(), Err(BUSY));
    assert_eq!(begin(wifi_scan_networks()).result(), Err(BUSY));
    accept();
    assert_eq!(join.result(), Ok(()));
}
#[test]
fn join_reports_driver_errors() {
    let _t = started();
    let config = Call::SetConfig("ap".into(), "password".into());
    for (call, error) in [(Call::Connect, EspErr::WIFI_SSID), (config, EspErr::WIFI_PASSWORD)] {
        fail(call, error);
        assert_eq!(begin(wifi_connect_to_network("ap", "password")).result(), Err(error));
        assert_eq!(count(&Call::Disconnect), 1);
        assert_eq!(wifi_get_connection_state(), WifiState::Disconnected);
        wifi_sta::with(|s| (s.fail.clear(), s.calls.clear()));
    }
    joined("ap");
}
#[test]
fn join_checks_the_lengths() {
    let _t = started();
    let (long, longest) = ("s".repeat(33), "s".repeat(32));
    for (ssid, password) in [("", "password"), (&*long, "password"), ("ap", &*"p".repeat(65))] {
        let (ssid, password) = (ssid.to_string(), password.to_string());
        let join = begin(async move { wifi_connect_to_network(&ssid, &password).await });
        assert_eq!(join.result(), Err(EspErr::INVALID_ARG));
        assert_eq!(count(&Call::Connect), 0);
    }
    assert!(has_log("SSID cannot be NULL"));
    calls();
    let password = "a".repeat(64);
    let expected = Call::SetConfig(longest.clone(), password.clone());
    let join = begin(async move { wifi_connect_to_network(&longest, &password).await });
    accept();
    assert_eq!(join.result(), Ok(()));
    assert_eq!(count(&expected), 1);
}
#[test]
fn six_refusals_end_the_join() {
    let _t = started();
    let join = begin(wifi_connect_to_network("ap", "password"));
    for retry in 1..=5 {
        refuse();
        assert!(has_log(&format!("Retry {retry}/5 to connect to the AP")));
    }
    assert_eq!(count(&Call::Connect), 6);
    assert!(join.waits());
    refuse();
    assert_eq!(join.result(), Err(EspErr::FAIL));
    assert!(has_log("Failed to connect after 5 attempts"));
    assert!(has_log("Failed to connect to WiFi network: ap"));
    assert_eq!(wifi_get_connection_state(), WifiState::Disconnected);
    // Nothing brings it back.
    calls();
    exec::run_for_ms(60_000);
    assert_eq!(calls(), []);
}
#[test]
fn join_gives_up_after_30_s() {
    let _t = started();
    assert_eq!(begin(wifi_connect_to_network("ap", "password")).after(), (Err(EspErr::TIMEOUT), 30_000));
    assert_eq!(count(&Call::Disconnect), 1);
    assert_eq!(wifi_get_connection_state(), WifiState::Disconnected);
}
/// A join is cancelled by dropping its future.
fn cancelled_after(ms: u64) {
    exec::block_on(async {
        let join = Box::pin(wifi_connect_to_network("ap", "password"));
        let _ = embassy_futures::select::select(embassy_time::Timer::after_millis(ms), join).await;
    });
    exec::run_until_idle();
}
#[test]
fn cancelled_join_disconnects_at_once() {
    let _t = started();
    cancelled_after(50);
    assert_eq!(count(&Call::Disconnect), 1);
    assert_eq!(wifi_get_connection_state(), WifiState::Disconnected);
    assert!(has_log("WiFi connection cancelled"));
    // The events that are still on their way change nothing.
    refuse();
    accept();
    assert_eq!(wifi_get_connection_state(), WifiState::Disconnected);
    assert_eq!(count(&Call::Connect), 1);
    drop_connection();
    joined("ap");
}
#[test]
fn cancel_while_the_join_waits_for_the_radio() {
    let _t = started();
    let scan = begin(wifi_scan_networks());
    cancelled_after(50);
    assert_eq!(count(&Call::Disconnect), 0);
    emit(StationEvent::ScanDone);
    // The join is gone, so the scan counts.
    assert_eq!(scan.result(), Ok(vec![]));
    assert_eq!(count(&Call::Connect), 0);
}
#[test]
fn cancel_wins_over_a_connection_made_at_the_same_time() {
    let _t = started();
    let mut join = Box::pin(wifi_connect_to_network("ap", "password"));
    // Poll it once by hand, so that nobody takes the result.
    let mut context = core::task::Context::from_waker(core::task::Waker::noop());
    assert!(join.as_mut().poll(&mut context).is_pending());
    exec::run_until_idle();
    accept();
    assert_eq!(wifi_get_connection_state(), WifiState::Connected);
    drop(join);
    exec::run_until_idle();
    assert_eq!(wifi_get_connection_state(), WifiState::Disconnected);
    assert_eq!(count(&Call::Disconnect), 1);
}

// ---- Reconnect ------------------------------------------------------------------

#[test]
fn lost_connection_comes_back_after_5_s() {
    let _t = started();
    joined("ap");
    calls();
    drop_connection();
    assert_eq!(wifi_get_connection_state_string(), "RECONNECTING");
    assert!(has_log("Connection lost, will attempt reconnection in 5000 ms"));
    assert_eq!(begin(wifi_scan_networks()).result(), Err(BUSY));
    exec::run_for_ms(4999);
    assert_eq!(calls(), []);
    exec::run_for_ms(1);
    assert_eq!(calls(), [Call::Connect]);
    assert_eq!(wifi_get_connection_state(), WifiState::Connecting);
    assert!(has_log("Attempting automatic reconnection to: ap"));
    // Six tries, a pause of 5 s, and so on for good.
    for round in 1..=3 {
        (0..6).for_each(|_| refuse());
        assert_eq!(wifi_get_connection_state(), WifiState::Reconnecting);
        assert_eq!(calls().len(), 5, "round {round}");
        exec::run_for_ms(5000);
        assert_eq!(calls(), [Call::Connect]);
    }
    assert!(has_log("Will retry connection in 5000 ms"));
    accept();
    assert_eq!(wifi_get_connection_state(), WifiState::Connected);
}
#[test]
fn no_reconnect_when_switched_off() {
    let _t = started();
    joined("ap");
    wifi_set_auto_reconnect(false);
    assert!(!wifi_is_auto_reconnect_enabled());
    drop_connection();
    assert_eq!(wifi_get_connection_state(), WifiState::Disconnected);
    // Switched off while it waits.
    wifi_set_auto_reconnect(true);
    joined("ap");
    drop_connection();
    assert_eq!(wifi_get_connection_state(), WifiState::Reconnecting);
    wifi_set_auto_reconnect(false);
    assert_eq!(wifi_get_connection_state(), WifiState::Disconnected);
    calls();
    exec::run_for_ms(60_000);
    assert_eq!(calls(), []);
}
#[test]
fn disconnect_forgets_the_network() {
    let _t = started();
    joined("ap");
    calls();
    assert_eq!(wifi_disconnect(), Ok(()));
    drop_connection();
    exec::run_for_ms(60_000);
    assert_eq!(wifi_get_connection_state(), WifiState::Disconnected);
    assert_eq!(calls(), [Call::Disconnect]);
}

// ---- Start and stop ----------------------------------------------------------------

#[test]
fn start_sets_up_the_driver_after_100_ms() {
    let _t = started();
    use wifi_core::Call::*;
    assert_eq!(now_ms(), 100);
    assert_eq!(wifi_core::with(|s| s.calls.clone()), [Init, SetModeSta, Start, SetPsNone, SetMaxTxPower(52)]);
    assert_eq!(exec::block_on(wifi_init()), Ok(()));
    assert!(has_log("WiFi already initialized"));
}
#[test]
fn failed_start_leaves_no_driver_behind() {
    let t = started();
    drop(t);
    for call in [wifi_core::Call::Init, wifi_core::Call::SetModeSta, wifi_core::Call::Start] {
        let _g = pm_hal::fake::start();
        pm_net::wifi::reset();
        exec::spawn(wifi_task());
        wifi_core::with(|s| s.fail = vec![(call, EspErr::NO_MEM)]);
        assert_eq!(exec::block_on(wifi_init()), Err(EspErr::NO_MEM), "{call:?}");
        assert!(!wifi_is_initialized() && !wifi_core::with(|s| s.init));
        // It can be tried again.
        wifi_core::with(|s| s.fail.clear());
        assert_eq!(exec::block_on(wifi_init()), Ok(()));
    }
}
#[test]
fn nothing_works_before_the_start() {
    let _g = pm_hal::fake::start();
    pm_net::wifi::reset();
    exec::spawn(wifi_task());
    assert_eq!(exec::block_on(wifi_scan_networks()), Err(EspErr::WIFI_NOT_INIT));
    assert_eq!(exec::block_on(wifi_connect_to_network("ap", "password")), Err(EspErr::WIFI_NOT_INIT));
    assert_eq!(exec::block_on(wifi_uninit()), Ok(()));
    assert_eq!(wifi_get_rssi(), 0);
}
#[test]
fn stop_and_start_again() {
    let t = started();
    for round in 1..=3 {
        joined("ap");
        wifi_sta::with(|s| s.rssi = Some(-55));
        assert_eq!(wifi_get_rssi(), -55);
        assert_eq!(exec::block_on(wifi_uninit()), Ok(()));
        assert!(!wifi_core::with(|s| s.init) && !wifi_is_initialized() && !wifi_is_auto_reconnect_enabled());
        assert_eq!(wifi_get_connection_state(), WifiState::Disconnected);
        wifi_sta::set_link(false);
        assert_eq!(exec::block_on(wifi_init()), Ok(()));
        assert!(wifi_is_auto_reconnect_enabled());
        assert_eq!(addresses(&t), round);
    }
}
#[test]
fn stop_waits_one_second_for_a_scan_or_join() {
    let _t = started();
    let scan = begin(wifi_scan_networks());
    assert_eq!(begin(wifi_uninit()).after(), (Err(EspErr::TIMEOUT), 1000));
    assert!(wifi_is_initialized());
    let stop = begin(wifi_uninit());
    let join = begin(wifi_connect_to_network("ap", "password"));
    exec::run_for_ms(500);
    emit(StationEvent::ScanDone);
    assert_eq!(scan.result(), Err(BUSY));
    assert_eq!(stop.result(), Ok(()));
    assert_eq!(join.result(), Err(EspErr::WIFI_NOT_INIT));
}
#[test]
fn failed_stop_can_be_repeated() {
    let _t = started();
    for call in [wifi_core::Call::Stop, wifi_core::Call::Deinit] {
        wifi_core::with(|s| s.fail = vec![(call, EspErr::WIFI_STOP_STATE)]);
        assert_eq!(exec::block_on(wifi_uninit()), Err(EspErr::WIFI_STOP_STATE));
        assert!(wifi_is_initialized() && wifi_core::with(|s| s.init));
    }
    // A driver that is stopped already is fine.
    wifi_core::with(|s| s.fail = vec![(wifi_core::Call::Stop, EspErr::WIFI_NOT_STARTED)]);
    assert_eq!(exec::block_on(wifi_uninit()), Ok(()));
    assert!(!wifi_is_initialized());
}
#[test]
fn wrong_password_ends_a_join_early() {
    let _t = started();
    // As recorded on a remote that was connected before. 8 and 2 say nothing about the password.
    let join = begin(wifi_connect_to_network("home", "wrong password"));
    for reason in [8, 15, 2] {
        emit(StationEvent::Disconnected { reason });
        assert!(join.waits());
    }
    emit(StationEvent::Disconnected { reason: 15 });
    assert_eq!(join.result(), Err(EspErr::WIFI_PASSWORD));
    assert_eq!(wifi_get_connection_state(), WifiState::Disconnected);
    assert_eq!(count(&Call::Connect), 4);
    // A weak signal can look the same once, and the count starts again with each join.
    let join = begin(wifi_connect_to_network("home", "password"));
    emit(StationEvent::Disconnected { reason: 15 });
    accept();
    assert_eq!(join.result(), Ok(()));
}
#[test]
fn lost_request_for_an_address_is_soon_repeated() {
    let t = started();
    // The first question can come twice.
    t.seen.borrow_mut().lost = 2;
    let join = begin(wifi_connect_to_network("home", "password"));
    wifi_sta::set_link(true);
    let (result, time) = join.after();
    assert_eq!(result, Ok(()));
    assert!(time < 5000, "{time} ms");
}
