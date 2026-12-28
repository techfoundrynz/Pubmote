use super::{
    receiver::{receiver_deinit, receiver_lock_channel, receiver_start},
    settings::{get_default_device_index, save_pairing_data, set_default_device_index},
    stats::stats_init,
    time::get_current_time_ms,
    transmitter::{transmitter_deinit, transmitter_start},
    worker::Worker,
};
use crate::modules::{
    comms::*,
    settings_state::settings_get_pairing,
    settings_types::{DEFAULT_PAIRING_SECRET_CODE, Mac},
    stats::{stats_set_signal_strength, stats_snapshot, stats_update},
};
use core::{
    ffi::CStr,
    sync::atomic::{AtomicBool, AtomicI32, AtomicU8, Ordering::SeqCst},
};
use pm_hal::{
    EspResult, loge, logi, logw,
    sync::Critical,
    task::{self, TaskConfig},
};

const TAG: &CStr = c"PUBREMOTE-CONNECTION";
const CONNECTION_TIMER_DELAY_MS: u32 = 20;
const RECONNECTING_DURATION_MS: i64 = 1000;
const TIMEOUT_DURATION_MS: i64 = 30000;

c_enum! { pub enum ConnectionState { Disconnected = 0, Connecting = 1, Connected = 2, Reconnecting = 3, } }
c_enum! { pub enum PairingState { Unpaired = 0, Pairing = 1, Pending = 2, Paired = 3, } }

static LAST_SAVED_CHANNEL: AtomicU8 = AtomicU8::new(0);
static TASK: Worker = Worker::new();
static CONNECTION_STATE: AtomicI32 = AtomicI32::new(ConnectionState::Disconnected as i32);
static PAIRING_STATE: AtomicI32 = AtomicI32::new(PairingState::Unpaired as i32);
static LAST_STATE_CHANGE: Critical<i64> = Critical::new(0);
/// What the user wants (menu connect and disconnect, incompatible receiver).
/// The remote never reconnects by itself: this only tells whether flows that the
/// user started, such as leaving the pairing screen, may restore the link.
static AUTO_RECONNECT: AtomicBool = AtomicBool::new(true);

/// Two reads are not a combined snapshot.
pub fn connection_get_state() -> ConnectionState {
    ConnectionState::from_raw(CONNECTION_STATE.load(SeqCst)).unwrap()
}
pub fn connection_get_pairing_state() -> PairingState {
    PairingState::from_raw(PAIRING_STATE.load(SeqCst)).unwrap()
}
/// Only for the pairing protocol and the pairing screen.
pub fn connection_update_pairing_state(state: PairingState) {
    PAIRING_STATE.store(state as i32, SeqCst);
}
/// Off after an explicit disconnect, on again with any connect.
pub fn connection_set_auto_reconnect(enabled: bool) {
    AUTO_RECONNECT.store(enabled, SeqCst);
}
pub fn connection_get_auto_reconnect() -> bool {
    AUTO_RECONNECT.load(SeqCst)
}
fn name(state: ConnectionState) -> &'static str {
    match state {
        ConnectionState::Disconnected => "DISCONNECTED",
        ConnectionState::Connecting => "CONNECTING",
        ConnectionState::Connected => "CONNECTED",
        ConnectionState::Reconnecting => "RECONNECTING",
    }
}
pub fn connection_update_state(state: ConnectionState) {
    let old = connection_get_state();
    if state != old {
        // tools/bench_check.py reads this line.
        logi!(TAG, "Connection state: {} -> {}", name(old), name(state));
    }
    CONNECTION_STATE.store(state as i32, SeqCst);
    LAST_STATE_CHANGE.set(get_current_time_ms());
    match connection_get_state() {
        ConnectionState::Disconnected => stats_init(),
        ConnectionState::Reconnecting => stats_set_signal_strength(-255),
        _ => {}
    }
    stats_update();
}

/// Remembers the channel that worked, or every wake would sweep for it again.
fn save_channel(channel: u8) {
    if channel != LAST_SAVED_CHANNEL.load(SeqCst) {
        let _ = save_pairing_data(); // logs its errors
        LAST_SAVED_CHANNEL.store(channel, SeqCst);
    }
}
/// One pass of the connection task. Public for the tests.
#[doc(hidden)]
pub fn connection_step() {
    let telemetry = stats_snapshot();
    let peer = settings_get_pairing();
    let in_state_ms = || get_current_time_ms() - LAST_STATE_CHANGE.get();
    let give_up = || {
        // Also stops the driver: the BLE reconnect timer would dial on.
        connection_update_state(ConnectionState::Disconnected);
        let _ = comms_disconnect_peer(&peer.remote_addr);
    };
    match connection_get_state() {
        // Final on purpose: the remote connects once at boot, and then only when
        // the user asks for it.
        ConnectionState::Disconnected => {}
        ConnectionState::Connected => {
            let data_gap_ms = get_current_time_ms() - telemetry.last_updated;
            if data_gap_ms > RECONNECTING_DURATION_MS {
                // Before RECONNECTING resets the signal strength.
                logw!(
                    TAG,
                    "Link stale: no data for {}ms (comms={}, channel={}, last RSSI={})",
                    data_gap_ms,
                    if comms_get_active_type() == CommsType::Ble { "BLE" } else { "ESPNOW" },
                    peer.channel,
                    telemetry.signal_strength
                );
                connection_update_state(ConnectionState::Reconnecting);
            }
        }
        ConnectionState::Connecting => {
            if in_state_ms() > TIMEOUT_DURATION_MS {
                give_up();
            } else if telemetry.last_updated > 0
                && get_current_time_ms() - telemetry.last_updated < RECONNECTING_DURATION_MS
            {
                connection_update_state(ConnectionState::Connected);
                save_channel(peer.channel);
            }
        }
        ConnectionState::Reconnecting => {
            if in_state_ms() > TIMEOUT_DURATION_MS {
                give_up();
            } else if get_current_time_ms() - telemetry.last_updated < RECONNECTING_DURATION_MS {
                connection_update_state(ConnectionState::Connected);
                save_channel(peer.channel);
            }
        }
    }
}
fn connection_task() {
    // If this task hangs, nothing reconnects any more, so the watchdog restarts
    // the remote. Connect attempts do not block, they finish in a callback.
    crate::boot::check(task::wdt_add());
    while !TASK.should_exit() {
        task::wdt_reset();
        connection_step();
        task::delay_ms(CONNECTION_TIMER_DELAY_MS);
    }
    logi!(TAG, "Connection management task ended");
    task::wdt_delete();
}

pub fn connection_connect_to_peer(mac: &Mac, channel: u8) {
    let lock = receiver_lock_channel();
    // Go to the saved channel at once instead of waiting for the sweep. Without
    // the lock this would race the sweep, which finds the channel anyway. For BLE
    // `channel` is an address type with bit 7 set.
    if lock.is_some() && comms_get_active_type() == CommsType::Espnow && (1..=14).contains(&channel) {
        let _ = comms_set_channel(channel);
    }
    let result = comms_connect_peer(mac, channel);
    drop(lock);

    if result.is_ok() {
        connection_set_auto_reconnect(true);
        connection_update_state(ConnectionState::Connecting);
    } else {
        loge!(TAG, "Failed to connect to peer");
    }
}
/// Derives the pairing state and the active peer from the saved devices. For
/// leaving the pairing screen, which resets the state.
pub fn connection_refresh_pairing_state() {
    let default_index = get_default_device_index();
    let state = if default_index >= 0 && (default_index as u8) < settings_get_pairing().device_count {
        // An aborted pairing may have replaced the active peer.
        set_default_device_index(default_index);
        PairingState::Paired
    } else if settings_get_pairing().secret_code != DEFAULT_PAIRING_SECRET_CODE {
        // Data of an old version, without a list of devices.
        PairingState::Paired
    } else {
        PairingState::Unpaired
    };
    connection_update_pairing_state(state);
}
/// May wait for tasks and the controller; call it from a worker.
pub fn connection_switch_comms_mode(kind: CommsType) -> EspResult {
    connection_deinit()?;
    connection_update_state(ConnectionState::Disconnected);
    transmitter_deinit()?;
    receiver_deinit()?;
    let mut result = comms_select_driver(kind).and_then(|()| comms_init());
    if result.is_err() && comms_get_active_type() == kind && comms_is_initialized() && comms_deinit().is_ok() {
        // A host that is half started or stopped had to end before a retry.
        result = comms_init();
    }
    result?;
    receiver_start()?;
    transmitter_start()?;
    connection_start()
}
pub fn connection_connect_to_default_peer() {
    if connection_get_pairing_state() == PairingState::Paired {
        let peer = settings_get_pairing();
        connection_connect_to_peer(&peer.remote_addr, peer.channel);
    }
}
pub fn connection_start() -> EspResult {
    if TASK.is_running() {
        return TASK.already_running();
    }
    connection_refresh_pairing_state();
    // No flash write for a reconnect on the channel that is already saved.
    LAST_SAVED_CHANNEL.store(settings_get_pairing().channel, SeqCst);
    TASK.start(TaskConfig { name: c"connection_task", stack: 3072, priority: 20, core: Some(0) }, connection_task)
}
pub fn connection_init() {
    crate::boot::check(connection_start());
    connection_connect_to_default_peer();
}
pub fn connection_deinit() -> EspResult {
    TASK.stop()
}
