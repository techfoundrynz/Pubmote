//! The Wi-Fi station. See `host/wifi_sta.rs` for the contract.
use super::wifi_core::with_controller;
use crate::{
    EspErr, EspResult,
    types::{ApRecord, StationEvent},
};
use alloc::vec::Vec;
use core::mem;
use esp_radio::wifi::event::{EventInfo, EventSubscriber};
use esp_wifi_sys_esp32s3::include as sys;

/// A driver for embassy-net.
pub use esp_radio::wifi::Interface;

pub fn interface() -> Option<Interface> {
    Interface::try_station()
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
    // SAFETY: as above. `esp_wifi_connect` only adds roaming, which is off.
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
