//! The Wi-Fi station. See `host/wifi_sta.rs` for the contract.
use super::wifi_core::with_controller;
use crate::{
    EspErr, EspResult,
    types::{ApRecord, StationEvent},
};
use alloc::vec::Vec;
use core::{ffi::c_void, mem, task::Context};
use embassy_net_driver::{Capabilities, Driver, HardwareAddress, LinkState, RxToken};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel};
use esp_radio::wifi::{
    self as radio,
    event::{EventInfo, EventSubscriber},
};
use esp_wifi_sys_esp32s3::include as sys;

/// A received frame, in the memory of the driver.
pub struct Frame {
    data: *mut u8,
    len: u16,
    buffer: *mut c_void,
}
// SAFETY: it has one owner, and the driver takes it back on any thread.
unsafe impl Send for Frame {}
impl Drop for Frame {
    fn drop(&mut self) {
        // SAFETY: the driver gave us this buffer, and it goes back once.
        unsafe { sys::esp_wifi_internal_free_rx_buffer(self.buffer) }
    }
}
impl RxToken for Frame {
    fn consume<R, F: FnOnce(&mut [u8]) -> R>(self, f: F) -> R {
        // SAFETY: the driver filled `len` bytes, and they are ours until the drop.
        f(unsafe { core::slice::from_raw_parts_mut(self.data, self.len.into()) })
    }
}
/// `esp-radio` has such a queue too, but only empties it while the station is joined. Frames that are still in it when
/// the driver goes would point to freed memory. So the frames come here, and [`drop_frames`] gives them back in time.
static FRAMES: Channel<CriticalSectionRawMutex, Frame, 16> = Channel::new();

/// Runs on the thread of the driver.
unsafe extern "C" fn received(data: *mut c_void, len: u16, buffer: *mut c_void) -> i32 {
    match FRAMES.try_send(Frame { data: data.cast(), len, buffer }) {
        Ok(()) => 0,
        Err(_) => EspErr::NO_MEM.0, // The frame is lost, as with a full mailbox in lwIP.
    }
}
/// Call after each start of the driver.
pub(super) fn receive_frames() {
    // SAFETY: plain driver call. It can only fail without a driver.
    unsafe { sys::esp_wifi_internal_reg_rxcb(sys::wifi_interface_t_WIFI_IF_STA, Some(received)) };
}
pub(super) fn drop_frames() {
    FRAMES.clear();
}

pub struct Interface(radio::Interface);
pub fn interface() -> Option<Interface> {
    radio::Interface::try_station().map(Interface)
}
impl Driver for Interface {
    type RxToken<'a> = Frame;
    type TxToken<'a> = <radio::Interface as Driver>::TxToken<'a>;
    fn receive(&mut self, cx: &mut Context) -> Option<(Frame, Self::TxToken<'_>)> {
        if FRAMES.poll_ready_to_receive(cx).is_pending() {
            return None;
        }
        let answer = self.transmit(cx)?;
        Some((FRAMES.try_receive().ok()?, answer))
    }
    fn transmit(&mut self, cx: &mut Context) -> Option<Self::TxToken<'_>> {
        Driver::transmit(&mut self.0, cx)
    }
    fn link_state(&mut self, cx: &mut Context) -> LinkState {
        self.0.link_state(cx)
    }
    fn capabilities(&self) -> Capabilities {
        self.0.capabilities()
    }
    fn hardware_address(&self) -> HardwareAddress {
        self.0.hardware_address()
    }
}

pub struct Events(EventSubscriber<'static>);
pub fn events() -> EspResult<Events> {
    with_controller(|controller| {
        let events = controller.subscribe().map_err(|_| EspErr::NO_MEM)?;
        // SAFETY: only the lifetime changes. The subscriber borrows nothing from the controller: it points to
        // the event channel, which is a static.
        Ok(Events(unsafe { mem::transmute::<EventSubscriber<'_>, EventSubscriber<'static>>(events) }))
    })?
}
impl Events {
    pub async fn next(&mut self) -> StationEvent {
        loop {
            match self.0.next_event_pure().await {
                EventInfo::StationDisconnected { reason, .. } => return StationEvent::Disconnected { reason },
                EventInfo::ScanDone { .. } => return StationEvent::ScanDone,
                _ => {}
            }
        }
    }
}

pub fn scan_start() -> EspResult {
    // SAFETY: plain driver call, checked by the driver itself. Without settings it uses its own.
    EspErr::check(unsafe { sys::esp_wifi_scan_start(core::ptr::null(), false) })
}
pub fn scan_stop() -> EspResult {
    // SAFETY: as above.
    EspErr::check(unsafe { sys::esp_wifi_scan_stop() })
}
pub fn scan_records(max: usize) -> EspResult<Vec<ApRecord>> {
    let mut count = 0u16;
    // SAFETY: writes one integer.
    EspErr::check(unsafe { sys::esp_wifi_scan_get_ap_num(&mut count) })?;
    count = count.min(max as u16);
    if count == 0 {
        return Ok(Vec::new());
    }
    let mut records: Vec<sys::wifi_ap_record_t> = Vec::new();
    records.try_reserve_exact(count.into()).map_err(|_| EspErr::NO_MEM)?;
    // SAFETY: there is room for `count` records. The driver fills that many at most and stores in `count` how
    // many it wrote.
    unsafe {
        EspErr::check(sys::esp_wifi_scan_get_ap_records(&mut count, records.as_mut_ptr()))?;
        records.set_len(count.into());
    }
    let open = sys::wifi_auth_mode_t_WIFI_AUTH_OPEN;
    Ok(records.iter().map(|r| ApRecord { ssid: r.ssid, rssi: r.rssi, open: r.authmode == open }).collect())
}
pub fn clear_ap_list() -> EspResult {
    // SAFETY: as above.
    EspErr::check(unsafe { sys::esp_wifi_clear_ap_list() })
}
pub fn set_config(ssid: &str, password: &str) -> EspResult {
    // SAFETY: all zeros is valid: numbers and false. They are also the defaults of the driver.
    let mut sta: sys::wifi_sta_config_t = unsafe { mem::zeroed() };
    let (Some(to_ssid), Some(to_password)) = (sta.ssid.get_mut(..ssid.len()), sta.password.get_mut(..password.len()))
    else {
        return Err(EspErr::INVALID_ARG);
    };
    to_ssid.copy_from_slice(ssid.as_bytes());
    to_password.copy_from_slice(password.as_bytes());
    sta.threshold.authmode = if password.is_empty() {
        sys::wifi_auth_mode_t_WIFI_AUTH_OPEN
    } else {
        sys::wifi_auth_mode_t_WIFI_AUTH_WPA2_PSK
    };
    sta.pmf_cfg.capable = true;
    // SAFETY: the driver copies the record.
    EspErr::check(unsafe {
        sys::esp_wifi_set_config(sys::wifi_interface_t_WIFI_IF_STA, &mut sys::wifi_config_t { sta })
    })
}
pub fn connect() -> EspResult {
    // SAFETY: as above. The function without `_internal` only adds roaming, which is off.
    EspErr::check(unsafe { sys::esp_wifi_connect_internal() })
}
pub fn disconnect() -> EspResult {
    // SAFETY: as above.
    EspErr::check(unsafe { sys::esp_wifi_disconnect_internal() })
}
pub fn rssi() -> EspResult<i8> {
    // SAFETY: all zeros is valid, and the driver fills it.
    let mut record: sys::wifi_ap_record_t = unsafe { mem::zeroed() };
    // SAFETY: writes one record.
    EspErr::check(unsafe { sys::esp_wifi_sta_get_ap_info(&mut record) })?;
    Ok(record.rssi)
}
