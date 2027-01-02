use crate::{
    bms::{bms_cells_received, bms_summary_received},
    boards::save_pairing_data,
    commands::process_board_data,
    connection::{PairingState, connection_get_pairing_state, connection_get_state},
    lights::lights_received,
    lock::lock_received,
    pairing::*,
    service::Service,
};
use crate::{comms::*, stats::*};
use core::{
    ffi::CStr,
    sync::atomic::{AtomicBool, Ordering::SeqCst},
};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel};
use pm_board::MIN_RCV_API_VERSION;
use pm_core::control::receiver::{RECEIVER_TASK_DELAY_MS, Sweep, must_sweep};
use pm_core::protocol::{command::*, protocol_decode_receiver_version};
use pm_hal::time::now_ms as get_current_time_ms;
use pm_hal::{
    EspErr, EspResult, logd, loge, logi, logw,
    sync::{Mutex, MutexGuard},
    task::Wdt,
    time::delay_ticks,
};
use pm_settings::{
    state::{settings_get_pairing, settings_set_channel, settings_set_saved_vehicle},
    types::Mac,
};

pub const RSSI_NONE: i32 = -100;
pub const RSSI_POOR: i32 = -95;
pub const RSSI_FAIR: i32 = -85;
pub const RSSI_GOOD: i32 = -75;

const TAG: &CStr = c"PUBMOTE-RECEIVER";
const RX_QUEUE_SIZE: usize = 10;
/// `COMM_LISP_PRINT` of the VESC.
const VESC_LISP_PRINT: u8 = 135;

static SERVICE: Service = Service::new();
static RX_QUEUE: Channel<CriticalSectionRawMutex, CommsEvent, RX_QUEUE_SIZE> = Channel::new();
/// False: packets are dropped.
static RX_OPEN: AtomicBool = AtomicBool::new(false);
static CHANNEL_MUTEX: Mutex<()> = Mutex::new(());

/// Runs on the Wi-Fi or BLE host task, so it must never wait.
fn on_comms_data_recv(src_mac: &Mac, data: &[u8], channel: u8, rssi: i32) {
    logd!(TAG, "RECEIVED");
    if data.is_empty() || !RX_OPEN.load(SeqCst) {
        return;
    }
    let mut event = CommsEvent::new(src_mac, data, channel, rssi);
    // The oldest packet makes room for the new one.
    while let Err(embassy_sync::channel::TrySendError::Full(back)) = RX_QUEUE.try_send(event) {
        let _ = RX_QUEUE.try_receive();
        event = back;
    }
}

fn is_pairing_start() -> bool {
    connection_get_pairing_state() == PairingState::Unpaired && pairing_is_screen_open()
}
fn process_data(event: &CommsEvent) {
    let is_pairing_start = is_pairing_start();
    // Only the first pairing packet may come from an unknown sender.
    if !comms_is_same_mac(&event.mac_addr, &settings_get_pairing().remote_addr) && !is_pairing_start {
        logd!(TAG, "Ignoring data from unknown MAC");
        return;
    }
    stats_set_signal_strength(event.rssi);

    let Some(payload) = comms_strip_headers(event.data(), comms_get_active_type()) else {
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
                    save_pairing_data();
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
            if connection_get_pairing_state() == PairingState::Pairing && pairing_is_screen_open() {
                logi!(TAG, "Process: Pairing bond");
                pairing_process_bond_event(data);
            }
        }
        REM_PAIR_COMPLETE => {
            if connection_get_pairing_state() == PairingState::Pending && pairing_is_screen_open() {
                logi!(TAG, "Process: Pairing complete");
                pairing_process_completion_event(data);
            }
        }
        REM_SET_CORE_DATA => {
            logd!(TAG, "Rec: Set data");
            process_board_data(data);
        }
        REM_LIGHTS => lights_received(data),
        REM_BMS_SUMMARY => bms_summary_received(data),
        REM_BMS_CELLS => bms_cells_received(data),
        REM_LOCK => lock_received(data),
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

/// One pass of the loop: at most one packet.
fn pass(sweep: &mut Sweep) {
    if let Ok(event) = RX_QUEUE.try_receive() {
        process_data(&event);
        sweep.received();
        return;
    }
    let is_pairing = is_pairing_start();
    let searching =
        must_sweep(connection_get_state(), is_pairing, get_current_time_ms(), stats_snapshot().last_updated)
            && comms_get_active_type() == CommsType::Espnow;
    if let Some(channel) = sweep.idle(searching, || settings_get_pairing().channel) {
        change_channel(channel, is_pairing);
    }
}
/// Permanent, on `Control`.
pub async fn receiver_task() {
    loop {
        SERVICE.started().await;
        logi!(TAG, "Registered RX callback");
        let mut sweep = Sweep::default();
        // If this loop hangs, telemetry and channel handling are silently lost, so the
        // watchdog restarts the remote.
        let watchdog = Wdt::new(c"receiver_task");
        while !SERVICE.should_exit() {
            watchdog.feed();
            pass(&mut sweep);
            delay_ticks(RECEIVER_TASK_DELAY_MS).await;
        }
        logi!(TAG, "RX task ended");
        drop(watchdog);
        SERVICE.ended();
    }
}

pub fn receiver_start() -> EspResult {
    if !SERVICE.is_running() {
        logi!(TAG, "Starting receiver task");
        RX_OPEN.store(true, SeqCst);
        comms_register_recv_cb(Some(on_comms_data_recv)).inspect_err(|_| close())?;
    }
    SERVICE.start()
}
fn close() {
    let _ = comms_register_recv_cb(None);
    RX_OPEN.store(false, SeqCst);
    RX_QUEUE.clear();
}
pub fn receiver_init() {
    pm_hal::check(receiver_start());
}
pub async fn receiver_deinit() -> EspResult {
    // First stop the driver from filling the queue.
    let _ = comms_register_recv_cb(None);
    if SERVICE.is_running() && SERVICE.stop().await.is_err() {
        loge!(TAG, "Receiver task did not exit in time");
        return Err(EspErr::TIMEOUT);
    }
    close();
    Ok(())
}
#[cfg(not(target_os = "none"))]
#[doc(hidden)]
pub mod fake {
    use super::*;
    use crate::pairing::pairing_set_screen_open;
    /// The state after a restart.
    pub fn reset() {
        SERVICE.reset();
        close();
        pairing_set_screen_open(false);
    }
    /// Somebody holds the lock of `receiver_lock_channel`.
    pub fn channel_is_locked() -> bool {
        CHANNEL_MUTEX.try_lock().is_none()
    }
}
