//! ESP-NOW frames. See `host/espnow.rs` for the contract.
//!
//! This calls the driver blob directly. The ESP-NOW type of `esp-radio` waits
//! for every sent frame, drops the address of the send callback and always adds a
//! broadcast peer.
use crate::{EspErr, EspResult, sync::Critical};
use core::slice;
use esp_wifi_sys_esp32s3::include as sys;

pub const MAX_DATA_LEN: usize = 250;
pub type RecvCb = fn(&[u8; 6], &[u8], u8, i32);
pub type SendCb = fn(&[u8; 6], bool);

static RECV: Critical<Option<RecvCb>> = Critical::new(None);
static SEND: Critical<Option<SendCb>> = Critical::new(None);

unsafe extern "C" fn on_recv(info: *const sys::esp_now_recv_info_t, data: *const u8, len: i32) {
    let Some(cb) = RECV.get() else { return };
    // SAFETY: the driver passes valid pointers that live until this returns.
    let (source, data, channel, rssi) = unsafe {
        let rx = &*(*info).rx_ctrl;
        (&*(*info).src_addr.cast(), slice::from_raw_parts(data, len as usize), rx.channel(), rx.rssi())
    };
    // The signed 8 bits of the driver, but the binding returns them without the sign.
    cb(source, data, channel as u8, rssi as u8 as i8 as i32);
}
unsafe extern "C" fn on_sent(info: *const sys::esp_now_send_info_t, status: sys::esp_now_send_status_t) {
    let Some(cb) = SEND.get() else { return };
    // SAFETY: as above.
    let peer = unsafe { &*(*info).des_addr.cast() };
    cb(peer, status == sys::esp_now_send_status_t_ESP_NOW_SEND_SUCCESS);
}

pub fn init() -> EspResult {
    // SAFETY: plain driver call, checked by the driver itself. So are the others.
    EspErr::check(unsafe { sys::esp_now_init() })
}
pub fn deinit() -> EspResult {
    // SAFETY: as above.
    EspErr::check(unsafe { sys::esp_now_deinit() })
}
pub fn register_recv_cb(cb: Option<RecvCb>) -> EspResult {
    RECV.set(cb);
    // SAFETY: the callback is a static function.
    EspErr::check(unsafe {
        if cb.is_some() { sys::esp_now_register_recv_cb(Some(on_recv)) } else { sys::esp_now_unregister_recv_cb() }
    })
}
pub fn register_send_cb(cb: Option<SendCb>) -> EspResult {
    SEND.set(cb);
    // SAFETY: as above.
    EspErr::check(unsafe {
        if cb.is_some() { sys::esp_now_register_send_cb(Some(on_sent)) } else { sys::esp_now_unregister_send_cb() }
    })
}
pub fn send(peer: &[u8; 6], data: &[u8]) -> EspResult {
    // SAFETY: the driver copies the frame before it returns.
    EspErr::check(unsafe { sys::esp_now_send(peer.as_ptr(), data.as_ptr(), data.len() as _) })
}
/// An all-zero record is valid: no keys, no encryption, station interface.
fn no_peer() -> sys::esp_now_peer_info_t {
    // SAFETY: only integers, a bool (false) and a raw pointer (null).
    unsafe { core::mem::zeroed() }
}
pub fn add_peer(peer: &[u8; 6], channel: u8) -> EspResult {
    let info = sys::esp_now_peer_info_t { peer_addr: *peer, channel, ..no_peer() };
    // SAFETY: the driver copies the record.
    EspErr::check(unsafe { sys::esp_now_add_peer(&info) })
}
pub fn del_peer(peer: &[u8; 6]) -> EspResult {
    // SAFETY: the driver only reads the address.
    EspErr::check(unsafe { sys::esp_now_del_peer(peer.as_ptr()) })
}
pub fn is_peer_exist(peer: &[u8; 6]) -> bool {
    // SAFETY: as above.
    unsafe { sys::esp_now_is_peer_exist(peer.as_ptr()) }
}
pub fn peer_channel(peer: &[u8; 6]) -> EspResult<u8> {
    let mut info = no_peer();
    // SAFETY: the driver fills in the record.
    EspErr::check(unsafe { sys::esp_now_get_peer(peer.as_ptr(), &mut info) })?;
    Ok(info.channel)
}
