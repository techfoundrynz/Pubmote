//! ESP-NOW transport.
use super::{
    comms::{CommsDriver, CommsType, DiscoveryCb, RecvCb, SendCb, comms_write_headers},
    settings_types::Mac,
};
use core::{
    ffi::CStr,
    sync::atomic::{AtomicBool, Ordering::SeqCst},
};
use pm_hal::{EspErr, EspResult, WifiCountry, espnow, loge, logi, logw, nvs, sync::Critical, wifi_core};

const TAG: &CStr = c"PUBREMOTE-ESPNOW-DRV";

#[derive(Clone, Copy)]
struct ChannelConfig {
    get: Option<fn() -> u8>,
    set: Option<fn(u8)>,
}
static IS_INITIALIZED: AtomicBool = AtomicBool::new(false);
static SHUTTING_DOWN: AtomicBool = AtomicBool::new(false);
static RECV_CB: Critical<Option<RecvCb>> = Critical::new(None);
static SEND_CB: Critical<Option<SendCb>> = Critical::new(None);
static CHANNEL: Critical<ChannelConfig> = Critical::new(ChannelConfig { get: None, set: None });

pub(super) fn bind_channel_config(get: Option<fn() -> u8>, set: Option<fn(u8)>) {
    CHANNEL.set(ChannelConfig { get, set });
}
fn initial_channel() -> u8 {
    CHANNEL.get().get.map_or(1, |get| get())
}
fn update_initial_channel(channel: u8) {
    if let Some(set) = CHANNEL.get().set {
        set(channel);
    }
}
fn on_espnow_recv(source: &Mac, data: &[u8], channel: u8, rssi: i32) {
    if let Some(cb) = RECV_CB.get() {
        cb(source, data, channel, rssi);
    }
}
fn on_espnow_sent(peer: &Mac, success: bool) {
    if let Some(cb) = SEND_CB.get() {
        cb(peer, success);
    }
}

fn unregister_callbacks() {
    let _ = espnow::register_recv_cb(None);
    let _ = espnow::register_send_cb(None);
}

/// NVS holds the RF calibration. Usually it is up already.
fn init_nvs() -> EspResult {
    match nvs::init() {
        Err(EspErr::NVS_NO_FREE_PAGES | EspErr::NVS_NEW_VERSION_FOUND) => {
            nvs::erase_all()?;
            nvs::init()
        }
        Err(EspErr::INVALID_STATE) => {
            logi!(TAG, "NVS already initialized");
            Ok(())
        }
        other => other,
    }
}

fn start_radio() -> EspResult {
    if !wifi_core::is_init() {
        match wifi_core::init() {
            Err(EspErr::INVALID_STATE) => {
                logw!(TAG, "WiFi already initialized (unexpected after wifi_uninit())");
            }
            result => result.inspect_err(|e| loge!(TAG, "Failed to initialize WiFi: {e}"))?,
        }
    }
    wifi_core::set_mode_sta()?;
    match wifi_core::start() {
        Err(EspErr::INVALID_STATE) => logw!(TAG, "WiFi already started (unexpected after wifi_uninit())"),
        result => result.inspect_err(|e| loge!(TAG, "Failed to start WiFi: {e}"))?,
    }
    let _ = wifi_core::set_ps_none(); // No power save for ESP-NOW (better performance)
    let _ = wifi_core::set_max_tx_power(52); // ~14 dBm for balanced power and range
    logi!(TAG, "ESP-NOW power settings configured");

    // Open the full range of channels.
    let country = WifiCountry { code: *b"JP", first_channel: 1, channels: 14, manual: true };
    if let Err(error) = wifi_core::set_country(&country) {
        logw!(TAG, "Failed to widen channel range: {error}");
    }
    let mut channel = initial_channel();
    if !(1..=14).contains(&channel) {
        channel = 1;
        update_initial_channel(channel);
    }
    if let Err(error) = wifi_core::set_channel(channel) {
        logw!(TAG, "Channel {channel} rejected ({error}), falling back to 1");
        update_initial_channel(1);
        wifi_core::set_channel(1)?;
    }
    espnow::init()?;
    espnow::register_recv_cb(Some(on_espnow_recv))?;
    espnow::register_send_cb(Some(on_espnow_sent))
}

/// Blocks for a long time: call it on `Worker`, like the other two below.
pub(super) fn espnow_driver_init() -> EspResult {
    if IS_INITIALIZED.load(SeqCst) {
        return if SHUTTING_DOWN.load(SeqCst) { Err(EspErr::INVALID_STATE) } else { Ok(()) };
    }
    init_nvs()?;
    if let Err(error) = start_radio() {
        unregister_callbacks();
        let _ = espnow::deinit();
        let _ = wifi_core::stop();
        let _ = wifi_core::deinit();
        return Err(error);
    }
    logi!(TAG, "ESP-NOW initialized successfully");
    IS_INITIALIZED.store(true, SeqCst);
    Ok(())
}

/// Accepts `Ok` and the listed errors, which mean "was not running".
fn stopped(what: &str, result: EspResult, fine: &[EspErr]) -> EspResult {
    match result {
        Err(error) if !fine.contains(&error) => {
            loge!(TAG, "{what} failed: {error}");
            Err(error)
        }
        _ => Ok(()),
    }
}

pub(super) fn espnow_driver_deinit() -> EspResult {
    if !IS_INITIALIZED.load(SeqCst) {
        return Ok(());
    }
    // Stay visible to comms_deinit(), but refuse the fast path of init until every
    // step succeeds. ESP-NOW may already be gone when the Wi-Fi stop fails.
    SHUTTING_DOWN.store(true, SeqCst);
    unregister_callbacks();
    stopped("esp_now_deinit", espnow::deinit(), &[EspErr::ESPNOW_NOT_INIT])?;
    stopped("esp_wifi_stop", wifi_core::stop(), &[EspErr::WIFI_NOT_INIT, EspErr::WIFI_NOT_STARTED])?;
    stopped("esp_wifi_deinit", wifi_core::deinit(), &[EspErr::WIFI_NOT_INIT])?;
    logi!(TAG, "ESP-NOW deinitialized");
    IS_INITIALIZED.store(false, SeqCst);
    SHUTTING_DOWN.store(false, SeqCst);
    Ok(())
}

pub(super) fn espnow_prepare_wifi() -> EspResult {
    if !IS_INITIALIZED.load(SeqCst) {
        return Ok(());
    }
    if SHUTTING_DOWN.load(SeqCst) {
        return espnow_driver_deinit();
    }
    unregister_callbacks();
    espnow::deinit()?;
    IS_INITIALIZED.store(false, SeqCst);
    // Keep the driver buffers, so the heap is not fragmented when IP networking
    // starts the driver again.
    let result = wifi_core::stop();
    logi!(TAG, "ESP-NOW stopped; retaining WiFi driver for IP handoff");
    result
}

/// For tests: the state after a restart.
#[cfg(not(target_os = "none"))]
pub(super) fn reset() {
    IS_INITIALIZED.store(false, SeqCst);
    SHUTTING_DOWN.store(false, SeqCst);
    RECV_CB.set(None);
    SEND_CB.set(None);
    CHANNEL.set(ChannelConfig { get: None, set: None });
}

pub struct EspnowDriver;
pub static ESPNOW_DRIVER: EspnowDriver = EspnowDriver;

impl CommsDriver for EspnowDriver {
    fn is_initialized(&self) -> bool {
        IS_INITIALIZED.load(SeqCst)
    }
    fn register_recv_cb(&self, cb: Option<RecvCb>) -> EspResult {
        RECV_CB.set(cb);
        Ok(())
    }
    fn register_send_cb(&self, cb: Option<SendCb>) -> EspResult {
        SEND_CB.set(cb);
        Ok(())
    }
    fn register_discovery_cb(&self, _cb: Option<DiscoveryCb>) -> EspResult {
        Err(EspErr::NOT_SUPPORTED)
    }
    fn send(&self, peer: &Mac, data: &[u8]) -> EspResult {
        let mut frame = [0; espnow::MAX_DATA_LEN];
        match comms_write_headers(&mut frame, data, CommsType::Espnow) {
            0 => Err(EspErr::INVALID_SIZE),
            len => espnow::send(peer, &frame[..len]),
        }
    }
    fn connect_peer(&self, peer: &Mac, channel: u8) -> EspResult {
        if espnow::is_peer_exist(peer) {
            espnow::del_peer(peer).inspect_err(|_| loge!(TAG, "Failed to delete peer"))?;
        }
        espnow::add_peer(peer, channel)
    }
    fn disconnect_peer(&self, peer: &Mac) -> EspResult {
        if espnow::is_peer_exist(peer) { espnow::del_peer(peer) } else { Err(EspErr::NOT_FOUND) }
    }
    fn peer_exists(&self, peer: &Mac) -> bool {
        espnow::is_peer_exist(peer)
    }
    fn get_peer_channel(&self, peer: &Mac) -> u8 {
        espnow::peer_channel(peer).unwrap_or(0)
    }
    fn set_channel(&self, channel: u8) -> EspResult {
        wifi_core::set_channel(channel)
    }
}
