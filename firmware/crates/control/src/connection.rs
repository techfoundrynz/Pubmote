use crate::{
    bms::bms_link_lost,
    boards::{get_default_device_index, save_pairing_data, set_default_device_index, stats_init},
    events,
    lights::lights_link_lost,
    lock::lock_link_lost,
    receiver::{receiver_deinit, receiver_lock_channel, receiver_start},
    service::Service,
    transmitter::{transmitter_deinit, transmitter_start},
};
use crate::{
    comms::*,
    stats::{stats_set_signal_strength, stats_snapshot, stats_update},
};
use core::{
    ffi::CStr,
    sync::atomic::{AtomicBool, AtomicI32, AtomicU8, Ordering::SeqCst},
};
use pm_core::control::connection::{CONNECTION_TIMER_DELAY_MS, LinkEvent, check_link};
pub use pm_core::control::connection::{ConnectionState, PairingState};
use pm_hal::time::now_ms as get_current_time_ms;
use pm_hal::{EspResult, loge, logi, logw, sync::Critical, task::Wdt, time::delay_ticks};
use pm_settings::{
    state::settings_get_pairing,
    types::{DEFAULT_PAIRING_SECRET_CODE, Mac},
};

const TAG: &CStr = c"PUBMOTE-CONNECTION";

static SERVICE: Service = Service::new();
static LAST_SAVED_CHANNEL: AtomicU8 = AtomicU8::new(0);
static CONNECTION_STATE: AtomicI32 = AtomicI32::new(ConnectionState::Disconnected as i32);
static PAIRING_STATE: AtomicI32 = AtomicI32::new(PairingState::Unpaired as i32);
static LAST_STATE_CHANGE: Critical<i64> = Critical::new(0);
/// What the user wants (menu connect and disconnect, incompatible receiver).
/// The remote never reconnects by itself: this only tells whether flows that the
/// user started, such as leaving the pairing screen, may restore the link.
static AUTO_RECONNECT: AtomicBool = AtomicBool::new(true);

/// Two reads are not a combined snapshot.
pub fn connection_get_state() -> ConnectionState {
    ConnectionState::from_raw(CONNECTION_STATE.load(SeqCst)).unwrap() // only valid values are stored
}
pub fn connection_get_pairing_state() -> PairingState {
    PairingState::from_raw(PAIRING_STATE.load(SeqCst)).unwrap() // only valid values are stored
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
pub fn connection_update_state(state: ConnectionState) {
    let old = connection_get_state();
    if state != old {
        // tools/bench_check.py reads this line.
        logi!(TAG, "Connection state: {} -> {}", old.name(), state.name());
    }
    CONNECTION_STATE.store(state as i32, SeqCst);
    LAST_STATE_CHANGE.set(get_current_time_ms());
    if state != ConnectionState::Connected {
        lights_link_lost();
        lock_link_lost();
        bms_link_lost();
    }
    match connection_get_state() {
        ConnectionState::Disconnected => stats_init(),
        ConnectionState::Reconnecting => stats_set_signal_strength(-255),
        _ => {}
    }
    stats_update();
    if state != old {
        events::connection();
    }
}

/// One look at the link: reports a change, and gives up a lost one.
fn check() {
    let telemetry = stats_snapshot();
    let peer = settings_get_pairing();
    let now = get_current_time_ms();
    match check_link(connection_get_state(), now, LAST_STATE_CHANGE.get(), telemetry.last_updated) {
        None => {}
        Some(LinkEvent::Stale { data_gap_ms }) => {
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
        Some(LinkEvent::Up) => {
            connection_update_state(ConnectionState::Connected);
            // Remember a new channel, or every wake would sweep for it again.
            if peer.channel != LAST_SAVED_CHANNEL.load(SeqCst) {
                save_pairing_data();
                LAST_SAVED_CHANNEL.store(peer.channel, SeqCst);
            }
        }
        Some(LinkEvent::GiveUp) => {
            connection_update_state(ConnectionState::Disconnected);
            let _ = comms_disconnect_peer(&peer.remote_addr);
        }
    }
}
/// Permanent, on `Control`.
pub async fn connection_task() {
    loop {
        SERVICE.started().await;
        // If this loop hangs, nothing reconnects any more, so the watchdog restarts the
        // remote.
        let watchdog = Wdt::new(c"connection_task");
        while !SERVICE.should_exit() {
            watchdog.feed();
            check();
            delay_ticks(CONNECTION_TIMER_DELAY_MS).await;
        }
        logi!(TAG, "Connection management task ended");
        drop(watchdog);
        SERVICE.ended();
    }
}

/// Never waits: a connect attempt finishes in the driver.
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
pub async fn connection_switch_comms_mode(kind: CommsType) -> EspResult {
    connection_deinit().await?;
    connection_update_state(ConnectionState::Disconnected);
    transmitter_deinit().await?;
    receiver_deinit().await?;
    let mut result = comms_select_driver(kind).await;
    if result.is_ok() {
        result = comms_init().await;
    }
    if result.is_err() && comms_get_active_type() == kind && comms_is_initialized() && comms_deinit().await.is_ok() {
        // A host that is half started or stopped had to end before a retry.
        result = comms_init().await;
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
    if !SERVICE.is_running() {
        connection_refresh_pairing_state();
        // No flash write for a reconnect on the channel that is already saved.
        LAST_SAVED_CHANNEL.store(settings_get_pairing().channel, SeqCst);
    }
    SERVICE.start()
}
pub fn connection_init() {
    pm_hal::check(connection_start());
    connection_connect_to_default_peer();
}
pub async fn connection_deinit() -> EspResult {
    SERVICE.stop().await
}
#[cfg(not(target_os = "none"))]
#[doc(hidden)]
pub mod fake {
    use super::*;
    /// The state after a restart.
    pub fn reset() {
        SERVICE.reset();
        lights_link_lost();
        lock_link_lost();
        bms_link_lost();
        CONNECTION_STATE.store(ConnectionState::Disconnected as i32, SeqCst);
        PAIRING_STATE.store(PairingState::Unpaired as i32, SeqCst);
        AUTO_RECONNECT.store(true, SeqCst);
        LAST_STATE_CHANGE.set(0);
    }
}
