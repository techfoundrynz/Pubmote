//! Sends the stick and button state to the board.
use crate::{
    bms::bms_next,
    comms::*,
    connection::{ConnectionState, connection_get_state},
    input_router::input_router_forwards_to_board,
    lights::lights_next,
    link::{link_sending, link_sent},
    lock::lock_next,
    receiver::receiver_lock_channel,
    remoteinputs::{remote_data, thumbstick_sample_now},
    service::Service,
    stats::{VehicleType, stats_snapshot},
};
use core::ffi::CStr;
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use embassy_time::{Duration, with_timeout};
use pm_board as board;
use pm_core::control::transmitter::{Pass, Send, Transmitter};
use pm_core::{input_types::RemoteData, protocol::*};
use pm_hal::time::now_ms as get_current_time_ms;
use pm_hal::{EspErr, EspResult, logd, loge, logi, sync::Critical, task::Wdt, time::delay_ticks};
use pm_settings::{
    state::settings_get_pairing,
    types::{Mac, PairingSettings},
};

const TAG: &CStr = c"PUBMOTE-TRANSMITTER";
const TX_ERROR_LOG_INTERVAL_MS: i64 = 1000;
const VERSION: [u8; 3] = [board::VERSION_MAJOR as u8, board::VERSION_MINOR as u8, board::VERSION_PATCH as u8];

static SERVICE: Service = Service::new();
static LAST_LOG_TIME: Critical<i64> = Critical::new(0);
/// How long to wait for the driver to report a frame. It takes 30 ms if the board does not answer.
const SENT_TIMEOUT: Duration = Duration::from_millis(100);
/// Whether the board got the frame.
static SENT: Signal<CriticalSectionRawMutex, bool> = Signal::new();

/// Runs on the Wi-Fi task.
fn on_data_sent(mac: &Mac, success: bool) {
    link_sent(success);
    SENT.signal(success);
    let [a, b, c, d, e, f] = *mac;
    if success {
        logd!(TAG, "Data sent successfully to {a:02X}:{b:02X}:{c:02X}:{d:02X}:{e:02X}:{f:02X}");
        return;
    }
    // A log line for each failure would fill the log.
    let now = get_current_time_ms();
    if connection_get_state() == ConnectionState::Connected && now - LAST_LOG_TIME.get() > TX_ERROR_LOG_INTERVAL_MS {
        LAST_LOG_TIME.set(now);
        loge!(TAG, "Failed to send data to {a:02X}:{b:02X}:{c:02X}:{d:02X}:{e:02X}:{f:02X}");
    }
}

fn send_input(transmitter: &mut Transmitter, pass: &Pass, peer: &PairingSettings) -> EspResult {
    let result = comms_send(&peer.remote_addr, &protocol_encode_input(peer.secret_code, &pass.input));
    match result {
        Ok(()) => {
            transmitter.input_sent(pass);
            logd!(TAG, "Sent command");
        }
        Err(error) => {
            if transmitter.input_failed(pass) {
                let peer_channel = comms_get_peer_channel(&peer.remote_addr);
                loge!(
                    TAG,
                    "Error sending remote data: {}  - Channel: {}, Peer Channel: {}",
                    error.0,
                    peer.channel,
                    peer_channel
                );
            }
        }
    }
    result
}
/// The position of this moment. Neutral while the user controls the menus.
fn input_for_board() -> RemoteData {
    thumbstick_sample_now();
    let input = remote_data();
    if input_router_forwards_to_board() { input } else { RemoteData::default() }
}
/// One pass of the loop. Returns the ticks to wait before the next one, and whether the driver has a frame to send.
fn pass(transmitter: &mut Transmitter) -> (u32, bool) {
    SENT.reset();
    let telemetry = stats_snapshot();
    let peer = settings_get_pairing();
    let pass = Pass {
        now: get_current_time_ms(),
        state: connection_get_state(),
        is_ble: comms_get_active_type() == CommsType::Ble,
        last_updated: telemetry.last_updated,
        vehicle_known: telemetry.vehicle_type != VehicleType::Unspecified as u8,
        input: input_for_board(),
    };
    let (mut failed, mut sending) = (false, false);
    let send = if board::TEST_MODE { Send::Nothing } else { transmitter.next(&pass) };
    let spare = send == Send::Spare;
    let lock = if spare { lock_next(pass.now, peer.secret_code) } else { None };
    let lights = if spare && lock.is_none() { lights_next(pass.now, peer.secret_code) } else { None };
    let bms = if spare && lock.is_none() && lights.is_none() { bms_next(pass.now, peer.secret_code) } else { None };
    let request = lock.as_ref().map(|packet| &packet[..]);
    let request = request.or(lights.as_ref().map(|packet| &packet[..])).or(bms.as_ref().map(|packet| &packet[..]));
    if (request.is_some() || matches!(send, Send::Version | Send::Input))
        && let Some(_lock) = receiver_lock_channel()
    {
        link_sending(pass.state);
        if let Some(packet) = request {
            sending = comms_send(&peer.remote_addr, packet).is_ok(); // Unanswered requests are repeated.
        } else if send == Send::Version {
            let _ = comms_send(&peer.remote_addr, &protocol_encode_version(peer.secret_code, VERSION));
            sending = comms_send(&peer.remote_addr, &protocol_encode_version_request(peer.secret_code)).is_ok();
            transmitter.version_sent(&pass);
        } else {
            sending = send_input(transmitter, &pass, &peer).is_ok();
            failed = !sending;
        }
    }
    (transmitter.finish(&pass, failed, get_current_time_ms()), sending && !pass.is_ble)
}
/// Permanent, on `Control`.
pub async fn transmitter_task() {
    let mut transmitter = Transmitter::new(board::TX_RATE_MS as u32);
    #[cfg(not(target_os = "none"))]
    if let Some(ms) = fake::ESPNOW_KEEPALIVE_MS.get() {
        transmitter = transmitter.with_espnow_keepalive(ms);
    }
    loop {
        SERVICE.started().await;
        logi!(TAG, "Registered TX callback");
        logi!(TAG, "TX task started");
        transmitter.restart(connection_get_state());
        // If this loop hangs, the board silently gets no more input, so the watchdog
        // restarts the remote.
        let watchdog = Wdt::new(c"transmitter_task");
        loop {
            watchdog.feed();
            let (ticks, sending) = pass(&mut transmitter);
            delay_ticks(ticks).await;
            // With a weak link, frames would queue up in the driver and the board would get old stick positions.
            if sending && with_timeout(SENT_TIMEOUT, SENT.wait()).await == Ok(false) {
                transmitter.frame_lost();
            }
            if SERVICE.should_exit() {
                break;
            }
        }
        logi!(TAG, "TX task ended");
        drop(watchdog);
        SERVICE.ended();
    }
}

pub fn transmitter_start() -> EspResult {
    if !SERVICE.is_running() {
        comms_register_send_cb(Some(on_data_sent)).inspect_err(|_| {
            let _ = comms_register_send_cb(None);
        })?;
    }
    SERVICE.start()
}
pub fn transmitter_init() {
    pm_hal::check(transmitter_start());
}
pub async fn transmitter_deinit() -> EspResult {
    if SERVICE.is_running() && SERVICE.stop().await.is_err() {
        loge!(TAG, "Transmitter task did not exit in time");
        return Err(EspErr::TIMEOUT);
    }
    let _ = comms_register_send_cb(None);
    Ok(())
}
#[cfg(not(target_os = "none"))]
#[doc(hidden)]
pub mod fake {
    use super::*;
    pub(super) static ESPNOW_KEEPALIVE_MS: Critical<Option<i64>> = Critical::new(None);
    /// For recordings of older firmware. Call it before the task starts. `reset` ends it.
    pub fn set_espnow_keepalive(ms: i64) {
        ESPNOW_KEEPALIVE_MS.set(Some(ms));
    }
    /// The state after a restart.
    pub fn reset() {
        ESPNOW_KEEPALIVE_MS.set(None);
        SERVICE.reset();
        LAST_LOG_TIME.set(0);
        crate::link::reset();
    }
}
