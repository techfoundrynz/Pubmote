use crate::{
    comms_ble::{self, BLE_DRIVER},
    espnow::{self, ESPNOW_DRIVER},
};
use core::sync::atomic::{AtomicBool, Ordering::SeqCst};
pub use pm_core::transport::*;
use pm_hal::{EspResult, Radio, exec, heap, sync::Critical};
use pm_settings::types::Mac;

/// Longest packet that the receiver looks at. The board sends at most 56 bytes. A
/// longer packet is cut: every length check fails for it as for the full one.
const MAX_EVENT_BYTES: usize = 64;
/// A received packet.
pub struct CommsEvent {
    pub mac_addr: Mac,
    data: [u8; MAX_EVENT_BYTES],
    len: u8,
    pub chan: u8,
    pub rssi: i32,
}
impl CommsEvent {
    pub fn new(mac_addr: &Mac, data: &[u8], chan: u8, rssi: i32) -> Self {
        let len = data.len().min(MAX_EVENT_BYTES);
        let mut event = CommsEvent { mac_addr: *mac_addr, data: [0; MAX_EVENT_BYTES], len: len as u8, chan, rssi };
        event.data[..len].copy_from_slice(&data[..len]);
        event
    }
    pub fn data(&self) -> &[u8] {
        &self.data[..self.len as usize]
    }
}
/// Runs on the radio task: source, data, channel (BLE: address type), RSSI.
pub type RecvCb = fn(&Mac, &[u8], u8, i32);
pub type SendCb = fn(&Mac, bool);
pub type DiscoveryCb = fn(&Mac, &str, i32);
/// A transport. `comms` calls the selected one. None of these functions waits.
pub trait CommsDriver: Sync {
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
    #[cfg(not(target_os = "none"))]
    if let Some(driver) = fake::DRIVER.get() {
        return driver;
    }
    driver(comms_get_active_type())
}
/// Lets a test record what goes to the driver.
#[cfg(not(target_os = "none"))]
#[doc(hidden)]
pub mod fake {
    use super::*;
    pub(super) static DRIVER: Critical<Option<&'static dyn CommsDriver>> = Critical::new(None);
    /// Replaces both drivers, `None` restores them. Init and deinit do nothing then.
    pub fn set_driver(driver: Option<&'static dyn CommsDriver>) {
        DRIVER.set(driver);
    }
    pub fn reset() {
        set_driver(None);
        CALLBACKS.set(Callbacks { recv: None, send: None, discovery: None });
        BLE_ACTIVE.store(false, SeqCst);
        espnow::reset();
        comms_ble::reset();
    }
}

/// Bind once during boot, before any transport starts. The callbacks run during
/// ESP-NOW initialization and must not block or call `comms`. The application
/// owns the saved channel, the driver checks it and reports a fallback through
/// `set`. `None` restores channel 1.
pub fn comms_bind_channel_config(get: Option<fn() -> u8>, set: Option<fn(u8)>) {
    espnow::bind_channel_config(get, set);
}
pub async fn comms_init() -> EspResult {
    #[cfg(not(target_os = "none"))]
    if fake::DRIVER.get().is_some() {
        return Ok(());
    }
    // Starting the radio takes long, so it runs on `Worker`.
    match comms_get_active_type() {
        CommsType::Espnow => exec::on_worker(espnow::espnow_driver_init).await?,
        CommsType::Ble => comms_ble::ble_driver_init().await?,
    }
    let driver = active();
    let callbacks = CALLBACKS.get();
    // A failed registration does not fail the init.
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
pub async fn comms_deinit() -> EspResult {
    #[cfg(not(target_os = "none"))]
    if fake::DRIVER.get().is_some() {
        return Ok(());
    }
    match comms_get_active_type() {
        CommsType::Espnow => exec::on_worker(espnow::espnow_driver_deinit).await,
        CommsType::Ble => comms_ble::ble_driver_deinit().await,
    }
}
/// Stops the active transport for IP networking, keeping ESP-NOW's Wi-Fi buffers.
pub async fn comms_prepare_wifi() -> EspResult {
    match comms_get_active_type() {
        CommsType::Espnow => exec::on_worker(espnow::espnow_prepare_wifi).await,
        CommsType::Ble => comms_deinit().await,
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
pub async fn comms_select_driver(kind: CommsType) -> EspResult {
    if comms_get_active_type() == kind {
        return Ok(());
    }
    let was_init = comms_is_initialized();
    if was_init {
        comms_deinit().await?;
    }
    BLE_ACTIVE.store(kind == CommsType::Ble, SeqCst);
    if was_init { comms_init().await } else { Ok(()) }
}
/// Whether [`comms_select_driver`] can change to `kind` now. The first use of a radio needs large blocks, and with time
/// the free memory can be in smaller pieces. After a restart it always fits.
pub fn comms_has_memory_for(kind: CommsType) -> bool {
    kind == comms_get_active_type()
        || match kind {
            CommsType::Espnow => heap::radio_fits(Radio::Wifi, 0),
            CommsType::Ble => heap::radio_fits(Radio::Bluetooth, comms_ble::missing_stack()),
        }
}
pub fn comms_get_active_type() -> CommsType {
    if BLE_ACTIVE.load(SeqCst) { CommsType::Ble } else { CommsType::Espnow }
}
pub fn comms_is_same_mac(a: &Mac, b: &Mac) -> bool {
    a == b
}
pub fn ble_is_connected() -> bool {
    comms_ble::ble_is_connected()
}
