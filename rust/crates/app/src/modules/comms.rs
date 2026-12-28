use super::{comms_ble, comms_ble::BLE_DRIVER, espnow, espnow::ESPNOW_DRIVER, settings_types::Mac};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering::SeqCst};
use pm_hal::{EspErr, EspResult, sync::Critical};
c_enum! { pub enum CommsType { Espnow = 0, Ble = 1, } }
pub struct CommsEvent {
    pub mac_addr: Mac,
    pub data: Vec<u8>,
    pub chan: u8,
    pub rssi: i32,
}
/// Runs on the radio task: source, data, channel (BLE: address type), RSSI.
pub type RecvCb = fn(&Mac, &[u8], u8, i32);
pub type SendCb = fn(&Mac, bool);
pub type DiscoveryCb = fn(&Mac, &str, i32);
/// A transport. `comms` calls the selected one.
pub trait CommsDriver: Sync {
    fn comms_type(&self) -> CommsType;
    fn name(&self) -> &'static str;
    fn init(&self) -> EspResult;
    fn deinit(&self) -> EspResult;
    fn is_initialized(&self) -> bool;
    fn register_recv_cb(&self, cb: Option<RecvCb>) -> EspResult;
    fn register_send_cb(&self, cb: Option<SendCb>) -> EspResult;
    fn register_discovery_cb(&self, cb: Option<DiscoveryCb>) -> EspResult;
    fn send(&self, peer: &Mac, data: &[u8]) -> EspResult;
    fn connect_peer(&self, peer: &Mac, channel: u8) -> EspResult;
    fn disconnect_peer(&self, peer: &Mac) -> EspResult;
    fn peer_exists(&self, peer: &Mac) -> bool;
    fn get_peer_channel(&self, peer: &Mac) -> u8;
    fn set_channel(&self, channel: u8) -> EspResult;
}

#[derive(Clone, Copy)]
struct Callbacks {
    recv: Option<RecvCb>,
    send: Option<SendCb>,
    discovery: Option<DiscoveryCb>,
}
/// Kept here, so that a newly selected driver gets them too.
static CALLBACKS: Critical<Callbacks> = Critical::new(Callbacks { recv: None, send: None, discovery: None });
static BLE_ACTIVE: AtomicBool = AtomicBool::new(false);

fn driver(kind: CommsType) -> &'static dyn CommsDriver {
    match kind {
        CommsType::Espnow => &ESPNOW_DRIVER,
        CommsType::Ble => &BLE_DRIVER,
    }
}
fn active() -> &'static dyn CommsDriver {
    driver(comms_get_active_type())
}

/// Bind once during boot, before any transport starts. The callbacks run during
/// ESP-NOW initialization and must not block or call `comms`. The application
/// owns the saved channel, the driver checks it and reports a fallback through
/// `set`. `None` restores channel 1.
pub fn comms_bind_channel_config(get: Option<fn() -> u8>, set: Option<fn(u8)>) {
    espnow::bind_channel_config(get, set);
}
pub fn comms_init() -> EspResult {
    let driver = active();
    driver.init()?;
    let callbacks = CALLBACKS.get();
    // As in C, a failed registration does not fail the init.
    if callbacks.recv.is_some() {
        let _ = driver.register_recv_cb(callbacks.recv);
    }
    if callbacks.send.is_some() {
        let _ = driver.register_send_cb(callbacks.send);
    }
    if callbacks.discovery.is_some() {
        let _ = driver.register_discovery_cb(callbacks.discovery);
    }
    Ok(())
}
pub fn comms_deinit() -> EspResult {
    active().deinit()
}
/// Stops the active transport for IP networking, keeping ESP-NOW's Wi-Fi buffers.
pub fn comms_prepare_wifi() -> EspResult {
    match comms_get_active_type() {
        CommsType::Espnow => espnow::espnow_prepare_wifi(),
        CommsType::Ble => comms_deinit(),
    }
}
pub fn comms_is_initialized() -> bool {
    active().is_initialized()
}
pub fn comms_register_recv_cb(cb: Option<RecvCb>) -> EspResult {
    CALLBACKS.with(|c| c.recv = cb);
    active().register_recv_cb(cb)
}
pub fn comms_register_send_cb(cb: Option<SendCb>) -> EspResult {
    CALLBACKS.with(|c| c.send = cb);
    active().register_send_cb(cb)
}
pub fn comms_register_discovery_cb(cb: Option<DiscoveryCb>) -> EspResult {
    CALLBACKS.with(|c| c.discovery = cb);
    active().register_discovery_cb(cb)
}
pub fn comms_send(peer: &Mac, data: &[u8]) -> EspResult {
    active().send(peer, data)
}
pub fn comms_connect_peer(peer: &Mac, channel: u8) -> EspResult {
    active().connect_peer(peer, channel)
}
pub fn comms_disconnect_peer(peer: &Mac) -> EspResult {
    active().disconnect_peer(peer)
}
pub fn comms_peer_exists(peer: &Mac) -> bool {
    active().peer_exists(peer)
}
pub fn comms_get_peer_channel(peer: &Mac) -> u8 {
    active().get_peer_channel(peer)
}
pub fn comms_set_channel(channel: u8) -> EspResult {
    active().set_channel(channel)
}
/// Switches the transport. A running one is stopped first and the new one
/// started; if the stop fails, the old one stays selected.
pub fn comms_select_driver(kind: CommsType) -> EspResult {
    if comms_get_active_type() == kind {
        return Ok(());
    }
    let was_init = comms_is_initialized();
    if was_init {
        comms_deinit()?;
    }
    BLE_ACTIVE.store(kind == CommsType::Ble, SeqCst);
    if was_init { comms_init() } else { Ok(()) }
}
pub fn comms_get_active_type() -> CommsType {
    if BLE_ACTIVE.load(SeqCst) { CommsType::Ble } else { CommsType::Espnow }
}
pub fn comms_is_same_mac(a: &Mac, b: &Mac) -> bool {
    a == b
}
pub const VESC_COMM_CUSTOM_APP_DATA: u8 = 36;
pub const PUBMOTE_MAGIC: u8 = 169;

fn header(kind: CommsType) -> &'static [u8] {
    match kind {
        CommsType::Ble => &[VESC_COMM_CUSTOM_APP_DATA, PUBMOTE_MAGIC],
        CommsType::Espnow => &[PUBMOTE_MAGIC],
    }
}
/// Transport headers + payload. Returns the length, or 0 if `out` is too small.
pub fn comms_write_headers(out: &mut [u8], data: &[u8], kind: CommsType) -> usize {
    let header = header(kind);
    let total = header.len() + data.len();
    let Some(out) = out.get_mut(..total) else { return 0 };
    let (start, rest) = out.split_at_mut(header.len());
    start.copy_from_slice(header);
    rest.copy_from_slice(data);
    total
}
/// The payload after the transport headers, or `None` if they are missing.
pub fn comms_strip_headers(data: &[u8], kind: CommsType) -> Option<&[u8]> {
    data.strip_prefix(header(kind))
}
pub fn ble_is_connected() -> bool {
    comms_ble::ble_is_connected()
}
