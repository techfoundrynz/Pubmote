//! The Bluetooth controller of `esp-radio`.
use super::phy_cal;
use crate::{EspErr, EspResult, Pool, heap};
use core::ffi::CStr;
use esp_hal::peripherals::BT;
use esp_radio::ble::{Config, TxPower, controller::BleConnector};

const TAG: &CStr = c"BLE_INIT";
/// `esp-radio` stops the firmware when the controller cannot get its memory. Its
/// largest block is smaller than this.
const MIN_BLOCK: usize = 16 * 1024;

/// Dropping it stops the controller.
pub type Port = BleConnector<'static>;

/// Only one can be open. `comms_ble` sees to it.
pub fn open() -> EspResult<Port> {
    if heap::largest_block(Pool::Internal) < MIN_BLOCK {
        return Err(EspErr::NO_MEM);
    }
    // The CONFIG_BT_* values of the C firmware that differ from the defaults.
    let config = Config::default()
        .with_default_tx_power(TxPower::P9)
        .with_max_connections(1)
        .with_scan_duplicate_list_count(100)
        .with_channel_assessment(true)
        .with_ping(true);
    phy_cal::load();
    // SAFETY: only this function uses the peripheral, and the last port is dropped
    // before the next one is opened.
    let bt = unsafe { BT::steal() };
    let port = heap::start_driver(|| {
        BleConnector::new(bt, config).map_err(|error| {
            loge!(TAG, "{error}");
            EspErr::INVALID_ARG
        })
    })?;
    phy_cal::store();
    Ok(port)
}
