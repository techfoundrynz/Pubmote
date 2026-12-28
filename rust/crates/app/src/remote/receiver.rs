use super::{
    commands::process_board_data,
    connection::{ConnectionState, PairingState, connection_get_pairing_state, connection_get_state},
    pairing::*,
    settings::save_pairing_data,
    time::get_current_time_ms,
    worker::Worker,
};
use crate::{
    modules::{
        comms::*,
        protocol::{command::*, protocol_decode_receiver_version},
        settings_state::{settings_get_pairing, settings_set_channel, settings_set_saved_vehicle},
        settings_types::Mac,
        stats::*,
    },
    ui::screen_status::is_pairing_screen_active,
};
use alloc::{boxed::Box, vec::Vec};
use core::ffi::CStr;
use pm_board::MIN_RCV_API_VERSION;
use pm_hal::{
    EspErr, EspResult, logd, loge, logi, logw,
    sync::{Mutex, MutexGuard, Queue},
    task::{self, TaskConfig},
};

pub const RSSI_NONE: i32 = -100;
pub const RSSI_POOR: i32 = -95;
pub const RSSI_FAIR: i32 = -85;
pub const RSSI_GOOD: i32 = -75;

const TAG: &CStr = c"PUBREMOTE-RECEIVER";
const RX_QUEUE_SIZE: usize = 10;
const CHANNEL_HOP_INTERVAL_MS: u32 = 200;
const RECEIVER_TASK_DELAY_MS: u32 = 5;
/// Stay this long on the saved channel after a lost connection. Then sweep: the
/// board may have moved, e.g. because its Wi-Fi joined an access point.
const RECONNECT_HOP_GRACE_MS: i64 = 3000;
const NUM_AVAIL_WIFI_CHANNELS: u8 = 14;
/// `COMM_LISP_PRINT` of the VESC.
const VESC_LISP_PRINT: u8 = 135;

static TASK: Worker = Worker::new();
struct RxQueue {
    /// Made once and kept, so that the task needs no lock to read from it.
    queue: Option<&'static Queue<CommsEvent>>,
    /// False: packets are dropped.
    open: bool,
}
static RX_QUEUE: Mutex<RxQueue> = Mutex::new(RxQueue { queue: None, open: false });
static CHANNEL_MUTEX: Mutex<()> = Mutex::new(());

/// Runs on the Wi-Fi or BLE host task, so it must never block.
fn on_comms_data_recv(src_mac: &Mac, data: &[u8], channel: u8, rssi: i32) {
    logd!(TAG, "RECEIVED");
    if data.is_empty() {
        return;
    }
    let Some(rx) = RX_QUEUE.try_lock() else { return };
    let (true, Some(queue)) = (rx.open, rx.queue) else { return };
    let mut copy = Vec::new();
    if copy.try_reserve_exact(data.len()).is_err() {
        loge!(TAG, "RX allocation failed ({} bytes)", data.len());
        return;
    }
    copy.extend_from_slice(data);
    let event = CommsEvent { mac_addr: *src_mac, data: copy, chan: channel, rssi };
    // The oldest packet makes room for the new one.
    if queue.spaces() == 0 {
        drop(queue.receive(0));
    }
    if queue.send(event, 0).is_err() {
        loge!(TAG, "Queue send failed");
    }
}

fn is_pairing_start() -> bool {
    connection_get_pairing_state() == PairingState::Unpaired && is_pairing_screen_active()
}
/// Public for the tests.
#[doc(hidden)]
pub fn receiver_process_data(event: &CommsEvent) {
    let is_pairing_start = is_pairing_start();
    // Only the first pairing packet may come from an unknown sender.
    if !comms_is_same_mac(&event.mac_addr, &settings_get_pairing().remote_addr) && !is_pairing_start {
        logd!(TAG, "Ignoring data from unknown MAC");
        return;
    }
    stats_set_signal_strength(event.rssi);

    let Some(payload) = comms_strip_headers(&event.data, comms_get_active_type()) else {
        logd!(TAG, "Ignoring data: missing required magic headers");
        return;
    };
    let Some((&command, data)) = payload.split_first() else {
        loge!(TAG, "Invalid data length: {}", payload.len());
        return;
    };
    logd!(TAG, "Command: {command}");

    match command {
        REM_VERSION => {
            if data.len() >= 2 {
                logi!(TAG, "Rec: Version: {}", data[1]);
            }
        }
        REM_RECEIVER_VERSION => {
            let Some(version) = protocol_decode_receiver_version(data) else { return };
            logi!(TAG, "Rec: Receiver API version: {}", version.api_version);
            if version.api_version < MIN_RCV_API_VERSION {
                handle_receiver_api_version_too_low(version.api_version as u8);
            }
            if let Some(vehicle_type) = version.vehicle_type {
                logi!(TAG, "Rec: Vehicle type: {vehicle_type}");
                stats_set_vehicle_type(vehicle_type);
                if settings_set_saved_vehicle(&event.mac_addr, vehicle_type) {
                    let _ = save_pairing_data(); // logs its errors
                }
            } else {
                stats_set_vehicle_type(VehicleType::Unspecified as u8);
            }
            stats_update();
        }
        REM_PAIR_INIT => {
            if is_pairing_start {
                logi!(TAG, "Process: Pairing init");
                pairing_process_init_event(data, event);
            }
        }
        REM_PAIR_BOND => {
            if connection_get_pairing_state() == PairingState::Pairing && is_pairing_screen_active() {
                logi!(TAG, "Process: Pairing bond");
                pairing_process_bond_event(data);
            }
        }
        REM_PAIR_COMPLETE => {
            if connection_get_pairing_state() == PairingState::Pending && is_pairing_screen_active() {
                logi!(TAG, "Process: Pairing complete");
                pairing_process_completion_event(data);
            }
        }
        REM_SET_CORE_DATA => {
            logd!(TAG, "Rec: Set data");
            process_board_data(data);
        }
        VESC_LISP_PRINT => {}
        _ => loge!(TAG, "Unknown command: {command}"),
    }
}

/// Held while the radio channel must not change. `None` after 1 s.
pub fn receiver_lock_channel() -> Option<MutexGuard<'static, ()>> {
    CHANNEL_MUTEX.lock_for(1000)
}
fn change_channel(channel: u8, is_pairing: bool) {
    logi!(TAG, "Switching to channel {channel}");
    let Some(_lock) = receiver_lock_channel() else {
        logw!(TAG, "Channel lock busy, skipping switch to {channel}");
        return;
    };
    // The radio refuses some channels (12 to 14) in some countries.
    if comms_set_channel(channel).is_err() {
        logw!(TAG, "Failed to set channel {channel}, skipping");
        return;
    }
    settings_set_channel(channel);
    if !is_pairing {
        // The peer must be on this channel before we can send to it.
        let _ = comms_connect_peer(&settings_get_pairing().remote_addr, channel);
    }
}

/// The channel sweep. Public for the tests.
#[doc(hidden)]
#[derive(Default)]
pub struct Sweep {
    waited_ms: u32,
    /// Not the saved channel: one that the radio refuses must not stop the sweep.
    cursor: u8,
}
impl Sweep {
    /// One pass of the receiver task.
    pub fn step(&mut self, queue: &Queue<CommsEvent>) {
        if let Some(event) = queue.receive(0) {
            receiver_process_data(&event);
            self.waited_ms = 0;
            return;
        }
        let is_pairing = is_pairing_start();
        let is_connecting = connection_get_state() == ConnectionState::Connecting;
        let is_reconnect_stale = connection_get_state() == ConnectionState::Reconnecting
            && get_current_time_ms() - stats_snapshot().last_updated > RECONNECT_HOP_GRACE_MS;
        let searching = is_connecting || is_pairing || is_reconnect_stale;
        if !searching || comms_get_active_type() != CommsType::Espnow {
            *self = Sweep::default();
        } else if self.waited_ms > CHANNEL_HOP_INTERVAL_MS {
            if self.cursor == 0 {
                self.cursor = settings_get_pairing().channel;
            }
            self.cursor = self.cursor % NUM_AVAIL_WIFI_CHANNELS + 1;
            change_channel(self.cursor, is_pairing);
            self.waited_ms = 0;
        } else {
            self.waited_ms += RECEIVER_TASK_DELAY_MS;
        }
    }
}
fn receiver_task() {
    logi!(TAG, "Registered RX callback");
    let queue = RX_QUEUE.lock().queue.unwrap();
    let mut sweep = Sweep::default();
    // If this task hangs, telemetry and channel handling are silently lost, so the
    // watchdog restarts the remote.
    crate::boot::check(task::wdt_add());
    while !TASK.should_exit() {
        task::wdt_reset();
        sweep.step(queue);
        task::delay_ms(RECEIVER_TASK_DELAY_MS);
    }
    logi!(TAG, "RX task ended");
    task::wdt_delete();
}

pub fn receiver_start() -> EspResult {
    if TASK.is_running() {
        return TASK.already_running();
    }
    let mut rx = RX_QUEUE.lock_for(1000).ok_or(EspErr::TIMEOUT)?;
    if rx.queue.is_none() {
        rx.queue = Some(Box::leak(Box::new(Queue::new(RX_QUEUE_SIZE).ok_or(EspErr::NO_MEM)?)));
    }
    rx.open = true;
    logi!(TAG, "Starting receiver task");
    let config = TaskConfig { name: c"receiver_task", stack: 4096, priority: 20, core: Some(0) };
    let result = comms_register_recv_cb(Some(on_comms_data_recv)).and_then(|()| TASK.start(config, receiver_task));
    if result.is_err() {
        let _ = comms_register_recv_cb(None);
        close(&mut rx);
    }
    result
}
fn close(rx: &mut RxQueue) {
    rx.open = false;
    if let Some(queue) = rx.queue {
        queue.clear();
    }
}
pub fn receiver_init() {
    crate::boot::check(receiver_start());
}
pub fn receiver_deinit() -> EspResult {
    // First stop the driver from filling the queue.
    let _ = comms_register_recv_cb(None);
    if TASK.is_running() && TASK.stop().is_err() {
        loge!(TAG, "Receiver task did not exit in time");
        return Err(EspErr::TIMEOUT);
    }
    close(&mut *RX_QUEUE.lock_for(1000).ok_or(EspErr::TIMEOUT)?);
    Ok(())
}
