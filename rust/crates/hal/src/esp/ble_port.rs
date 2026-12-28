//! HCI transport over the Bluetooth controller of `esp-radio`.
use super::phy_cal;
use crate::{
    EspErr, EspResult, Pool,
    ble_host::Port,
    heap, loge,
    sync::{Mutex, Semaphore},
};
use core::{
    ffi::CStr,
    future::Future,
    pin::pin,
    ptr,
    task::{Context, Poll, RawWaker, RawWakerVTable, Waker},
};
use esp_hal::peripherals::BT;
use esp_radio::ble::{Config, TxPower, controller::BleConnector};

const TAG: &CStr = c"BLE_INIT";
/// `esp-radio` stops the firmware when the controller cannot get its memory. Its
/// largest block is smaller than this.
const MIN_BLOCK: usize = 16 * 1024;

pub struct VhciPort;
pub static PORT: VhciPort = VhciPort;

static CONNECTOR: Mutex<Option<BleConnector<'static>>> = Mutex::new(None);
/// Given for a new packet, and by `wake`.
static READY: Semaphore = Semaphore::new();

/// A waker without data: every operation works on `READY`.
static WAKER: RawWakerVTable = RawWakerVTable::new(|_| RAW_WAKER, |_| READY.give(), |_| READY.give(), |_| {});
const RAW_WAKER: RawWaker = RawWaker::new(ptr::null(), &WAKER);

impl Port for VhciPort {
    fn open(&self) -> EspResult {
        let mut connector = CONNECTOR.lock();
        if connector.is_some() {
            return Err(EspErr::INVALID_STATE);
        }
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
        // SAFETY: only this module uses the peripheral, and `CONNECTOR` holds the
        // one controller made from it.
        let bt = unsafe { BT::steal() };
        let new = heap::start_driver(|| {
            BleConnector::new(bt, config).map_err(|error| {
                loge!(TAG, "{error}");
                EspErr::INVALID_ARG
            })
        })?;
        *connector = Some(new);
        drop(connector);
        phy_cal::store();
        Ok(())
    }
    fn close(&self) -> EspResult {
        drop(CONNECTOR.lock().take());
        Ok(())
    }
    fn send(&self, packet: &[u8]) {
        if let Some(connector) = &mut *CONNECTOR.lock() {
            let _ = connector.write(packet);
        }
    }
    fn recv(&self, buf: &mut [u8], timeout_ms: u32) -> usize {
        let len = read(buf);
        if len > 0 || !READY.take(timeout_ms) { len } else { read(buf) }
    }
    fn wake(&self) {
        READY.give();
    }
}
/// Reads one packet, or arranges that `READY` is given for the next one.
fn read(buf: &mut [u8]) -> usize {
    let mut connector = CONNECTOR.lock();
    let Some(connector) = &mut *connector else { return 0 };
    // SAFETY: the functions of the table are thread-safe and use no data.
    let waker = unsafe { Waker::from_raw(RAW_WAKER) };
    // Only `read_async` can register a waker. It returns bytes, so take the type
    // byte this way. The controller queues whole packets, so the rest is there.
    let ready = pin!(connector.read_async(&mut buf[..1])).poll(&mut Context::from_waker(&waker));
    if !matches!(ready, Poll::Ready(Ok(1))) {
        return 0;
    }
    // Event: code, length. ACL: handle, 16-bit length.
    let header = if buf[0] == 4 { 3 } else { 5 };
    let _ = connector.read(&mut buf[1..header]);
    let len = if buf[0] == 4 { buf[2] as usize } else { u16::from_le_bytes([buf[3], buf[4]]) as usize };
    let end = (header + len).min(buf.len());
    let _ = connector.read(&mut buf[header..end]);
    end
}
