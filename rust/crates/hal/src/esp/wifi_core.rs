//! The Wi-Fi driver itself, `esp_wifi_init` to `esp_wifi_deinit`. ESP-NOW and
//! the station share it. See `host/wifi_core.rs` for the contract.
//!
//! `esp-radio` owns the driver: its init tables, tasks and interrupts. The rest
//! calls the driver blob directly, because `esp-radio` cannot set a country with
//! a channel range or report stop errors.
use super::{heap, phy_cal};
use crate::{EspErr, EspResult, sync::Mutex, types::WifiCountry};
use esp_hal::peripherals::WIFI;
use esp_radio::wifi::{ControllerConfig, WifiController, WifiError};
use esp_wifi_sys_esp32s3::include as sys;

static CONTROLLER: Mutex<Option<WifiController<'static>>> = Mutex::new(None);

/// Runs `f` with the controller, for scan, join and network frames.
/// `WIFI_NOT_INIT` while the driver is down.
pub fn with_controller<R>(f: impl FnOnce(&mut WifiController<'static>) -> R) -> EspResult<R> {
    CONTROLLER.lock().as_mut().map(f).ok_or(EspErr::WIFI_NOT_INIT)
}

pub(crate) fn wifi_error(error: WifiError) -> EspErr {
    match error {
        WifiError::OutOfMemory => EspErr::NO_MEM,
        WifiError::InvalidArguments => EspErr::INVALID_ARG,
        WifiError::Unsupported => EspErr::NOT_SUPPORTED,
        WifiError::InvalidSsid => EspErr::WIFI_SSID,
        WifiError::InvalidPassword => EspErr::WIFI_PASSWORD,
        WifiError::NotConnected => EspErr::WIFI_NOT_CONNECT,
        WifiError::InUse => EspErr::INVALID_STATE,
        _ => EspErr::FAIL,
    }
}

pub fn init() -> EspResult {
    let mut controller = CONTROLLER.lock();
    if controller.is_some() {
        return Ok(());
    }
    // Buffer counts from the CONFIG_ESP_WIFI_* values in sdkconfig. The driver
    // table in esp-radio has no static TX buffers, so frames come from the heap.
    let config = ControllerConfig::default()
        .with_static_rx_buf_num(4)
        .with_dynamic_rx_buf_num(16)
        .with_dynamic_tx_buf_num(16)
        .with_rx_queue_size(16)
        .with_tx_queue_size(16)
        .with_rx_ba_win(6)
        .with_espnow_max_encrypt_num(7);
    phy_cal::load();
    // SAFETY: only this module uses the peripheral, and `CONTROLLER` holds the
    // one controller made from it.
    let wifi = unsafe { WIFI::steal() };
    *controller = Some(heap::start_driver(|| WifiController::new(wifi, config).map_err(wifi_error))?);
    drop(controller);
    phy_cal::store();
    Ok(())
}
pub fn is_init() -> bool {
    CONTROLLER.lock().is_some()
}
pub fn set_mode_sta() -> EspResult {
    // SAFETY: plain driver call, checked by the driver itself.
    EspErr::check(unsafe { sys::esp_wifi_set_mode(sys::wifi_mode_t_WIFI_MODE_STA) })
}
pub fn start() -> EspResult {
    // SAFETY: as above.
    EspErr::check(unsafe { sys::esp_wifi_start() })
}
pub fn stop() -> EspResult {
    // SAFETY: as above.
    EspErr::check(unsafe { sys::esp_wifi_stop() })
}
pub fn deinit() -> EspResult {
    let Some(controller) = CONTROLLER.lock().take() else { return Err(EspErr::WIFI_NOT_INIT) };
    drop(controller);
    // `esp-radio` only logs a failed teardown, so ask the driver.
    let mut mode = 0;
    // SAFETY: writes one integer.
    let code = unsafe { sys::esp_wifi_get_mode(&mut mode) };
    if code == EspErr::WIFI_NOT_INIT.0 { Ok(()) } else { Err(EspErr::FAIL) }
}
pub fn set_ps_none() -> EspResult {
    // SAFETY: as above.
    EspErr::check(unsafe { sys::esp_wifi_set_ps(sys::wifi_ps_type_t_WIFI_PS_NONE) })
}
pub fn set_max_tx_power(quarter_dbm: i8) -> EspResult {
    // SAFETY: as above.
    EspErr::check(unsafe { sys::esp_wifi_set_max_tx_power(quarter_dbm) })
}
pub fn set_country(country: &WifiCountry) -> EspResult {
    let raw = sys::wifi_country_t {
        cc: [country.code[0] as _, country.code[1] as _, 0],
        schan: country.first_channel,
        nchan: country.channels,
        max_tx_power: 0,
        policy: if country.manual {
            sys::wifi_country_policy_t_WIFI_COUNTRY_POLICY_MANUAL
        } else {
            sys::wifi_country_policy_t_WIFI_COUNTRY_POLICY_AUTO
        },
    };
    // SAFETY: the driver copies the record.
    EspErr::check(unsafe { sys::esp_wifi_set_country(&raw) })
}
pub fn set_channel(channel: u8) -> EspResult {
    // SAFETY: as above.
    EspErr::check(unsafe { sys::esp_wifi_set_channel(channel, sys::wifi_second_chan_t_WIFI_SECOND_CHAN_NONE) })
}
