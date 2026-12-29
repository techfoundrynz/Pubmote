//! The Bluetooth controller of `esp-radio`.
use super::{
    phy_cal,
    phy_track::{self, Radio},
};
use crate::{EspErr, EspResult, Pool, heap};
use core::{ffi::CStr, ops::Deref};
use esp_hal::peripherals::BT;
use esp_radio::ble::{Config, TxPower, controller::BleConnector};

const TAG: &CStr = c"BLE_INIT";
/// `esp-radio` stops the firmware when the controller cannot get its memory. Its
/// largest block is smaller than this.
const MIN_BLOCK: usize = 16 * 1024;

/// Dropping it stops the controller.
pub struct Port {
    // Dropped first, while the radio still has power.
    _tracking: Tracking,
    controller: BleConnector<'static>,
}
impl Deref for Port {
    type Target = BleConnector<'static>;
    fn deref(&self) -> &Self::Target {
        &self.controller
    }
}
struct Tracking;
impl Drop for Tracking {
    fn drop(&mut self) {
        phy_track::stop(Radio::Bluetooth);
    }
}

/// Only one can be open. `comms_ble` sees to it.
pub fn open() -> EspResult<Port> {
    if heap::largest_block(Pool::Internal) < MIN_BLOCK {
        return Err(EspErr::NO_MEM);
    }
    // Only what differs from the defaults.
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
    let controller = heap::start_driver(|| {
        BleConnector::new(bt, config).map_err(|error| {
            loge!(TAG, "{error}");
            EspErr::INVALID_ARG
        })
    })?;
    phy_cal::store();
    if let Err(error) = phy_track::start(Radio::Bluetooth) {
        loge!(TAG, "no temperature tracking ({:#x})", error.0);
    }
    Ok(Port { _tracking: Tracking, controller })
}
