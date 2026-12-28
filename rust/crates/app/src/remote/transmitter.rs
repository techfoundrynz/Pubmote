//! Sends the stick and button state to the board.
use super::{
    connection::{ConnectionState, connection_get_state},
    input_router::input_router_forwards_to_board,
    receiver::receiver_lock_channel,
    remoteinputs::remote_data,
    time::get_current_time_ms,
    worker::Worker,
};
use crate::modules::{
    comms::*,
    input_types::RemoteData,
    protocol::*,
    settings_state::settings_get_pairing,
    settings_types::Mac,
    stats::{VehicleType, stats_snapshot},
};
use core::ffi::CStr;
use pm_board as board;
use pm_hal::{
    EspErr, EspResult, logd, loge, logi,
    sync::Critical,
    task::{self, TaskConfig},
};

const TAG: &CStr = c"PUBREMOTE-TRANSMITTER";
/// BLE: never send faster than this. The stack shares its buffers between both
/// directions, so sending more than the link can take also stops telemetry.
const BLE_MIN_SEND_INTERVAL_MS: i64 = 20;
/// BLE: how often unchanged data is sent. This is also the keepalive: the board
/// stops its telemetry 1 s after it last heard us, and 500 ms left too little
/// margin.
const BLE_POKE_INTERVAL_MS: i64 = 100;
/// BLE: pause after a failed write, so that the buffers can drain.
const BLE_BACKOFF_MS: i64 = 100;
const TX_ERROR_LOG_INTERVAL_MS: i64 = 1000;
const MAX_UPDATE_DELAY_MS: i64 = 500;
const VERSION_RETRIES: u32 = 10;
const VERSION_RETRY_INTERVAL_MS: i64 = 500;
const TX_RATE_MS: i64 = board::TX_RATE_MS as i64;

static TASK: Worker = Worker::new();
/// Outlives the task, as in C.
static LAST_SEND_TIME: Critical<i64> = Critical::new(0);

/// Runs on the Wi-Fi task.
fn on_data_sent(mac: &Mac, success: bool) {
    static LAST_LOG_TIME: Critical<i64> = Critical::new(0);
    let [a, b, c, d, e, f] = *mac;
    if success {
        logd!(TAG, "Data sent successfully to {a:02X}:{b:02X}:{c:02X}:{d:02X}:{e:02X}:{f:02X}");
        return;
    }
    // Errors at the send rate would block the serial log and the CPU.
    let now = get_current_time_ms();
    if connection_get_state() == ConnectionState::Connected && now - LAST_LOG_TIME.get() > TX_ERROR_LOG_INTERVAL_MS {
        LAST_LOG_TIME.set(now);
        loge!(TAG, "Failed to send data to {a:02X}:{b:02X}:{c:02X}:{d:02X}:{e:02X}:{f:02X}");
    }
}

/// Compares bits like the `memcmp` in C, so -0.0 differs from 0.0 and a NaN
/// equals itself.
fn same_bits(a: &RemoteData, b: &RemoteData) -> bool {
    let bits = |d: &RemoteData| (d.js_y.to_bits(), d.js_x.to_bits(), d.bt_c, d.bt_z, d.is_rev);
    bits(a) == bits(b)
}

/// State of the transmitter task. Public for the tests.
#[doc(hidden)]
pub struct Transmitter {
    last_message: RemoteData,
    last_connection_state: ConnectionState,
    should_emit_version: bool,
    version_retries_remaining: u32,
    last_version_request_time: i64,
    ble_backoff_until: i64,
    last_error_log_time: i64,
}
impl Transmitter {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Transmitter {
            last_message: RemoteData::default(),
            last_connection_state: connection_get_state(),
            should_emit_version: false,
            version_retries_remaining: 0,
            last_version_request_time: 0,
            ble_backoff_until: 0,
            last_error_log_time: 0,
        }
    }
    /// One pass of the loop. Returns the ms to wait before the next one. `input`
    /// must be neutral while the board must not get the controls.
    pub fn step(&mut self, input: RemoteData) -> u32 {
        let telemetry = stats_snapshot();
        let peer = settings_get_pairing();
        let mut tx_failed = false;
        let new_time = get_current_time_ms();

        if connection_get_state() == ConnectionState::Connected
            && self.last_connection_state != ConnectionState::Connected
        {
            self.should_emit_version = true;
            self.version_retries_remaining = VERSION_RETRIES;
            self.last_version_request_time = new_time;
        } else if connection_get_state() == ConnectionState::Connected
            && telemetry.vehicle_type == VehicleType::Unspecified as u8
            && !self.should_emit_version
            // Counts from the request, not from the send, or every pass that has to
            // wait for its turn would use up a retry.
            && self.version_retries_remaining > 0
            && new_time - self.last_version_request_time > VERSION_RETRY_INTERVAL_MS
        {
            self.should_emit_version = true;
            self.version_retries_remaining -= 1;
            self.last_version_request_time = new_time;
        }

        let mut should_transmit = connection_get_state() != ConnectionState::Disconnected && !board::TEST_MODE;
        let telemetry_stale = new_time - telemetry.last_updated > MAX_UPDATE_DELAY_MS;
        let link_settled = connection_get_state() == ConnectionState::Connected && !telemetry_stale;
        let data_changed = !same_bits(&input, &self.last_message);
        let is_ble = comms_get_active_type() == CommsType::Ble;
        let since_send = new_time - LAST_SEND_TIME.get();

        if should_transmit && is_ble {
            let interval = if data_changed { BLE_MIN_SEND_INTERVAL_MS } else { BLE_POKE_INTERVAL_MS };
            if new_time < self.ble_backoff_until || since_send < interval {
                should_transmit = false;
            }
        } else if should_transmit {
            // ESP-NOW: skip unchanged data only while telemetry flows. During a
            // search the receiver stays 200 ms per channel and the board answers
            // only when it hears us, so every pass must send. The same when
            // telemetry stalls, to recover before the link counts as lost.
            if link_settled && !data_changed && since_send < MAX_UPDATE_DELAY_MS {
                should_transmit = false;
            }
        } else {
            LAST_SEND_TIME.set(new_time);
        }

        if should_transmit && let Some(_lock) = receiver_lock_channel() {
            if self.should_emit_version {
                // Instead of the input packet, so that at most two writes go out
                // per pass. As in C, errors are not looked at.
                let version = [board::VERSION_MAJOR as u8, board::VERSION_MINOR as u8, board::VERSION_PATCH as u8];
                let _ = comms_send(&peer.remote_addr, &protocol_encode_version(peer.secret_code, version));
                let _ = comms_send(&peer.remote_addr, &protocol_encode_version_request(peer.secret_code));
                self.should_emit_version = false;
                LAST_SEND_TIME.set(new_time);
            } else {
                match comms_send(&peer.remote_addr, &protocol_encode_input(peer.secret_code, &input)) {
                    Ok(()) => {
                        self.last_message = input;
                        LAST_SEND_TIME.set(new_time);
                        logd!(TAG, "Sent command");
                    }
                    Err(error) => {
                        tx_failed = true;
                        if is_ble {
                            self.ble_backoff_until = new_time + BLE_BACKOFF_MS;
                        }
                        self.log_error(error, new_time, &peer.remote_addr, peer.channel);
                    }
                }
            }
        }

        self.last_connection_state = connection_get_state();
        // A lost ESP-NOW frame gains from a quick retry. A failed BLE write means
        // full buffers, so a retry would make it worse.
        let fast_retry = tx_failed && !is_ble && connection_get_state() == ConnectionState::Connected;
        let target_rate = if fast_retry { TX_RATE_MS / 4 } else { TX_RATE_MS };
        let elapsed = get_current_time_ms() - new_time;
        if (0..target_rate).contains(&elapsed) { (target_rate - elapsed) as u32 } else { 1 }
    }
    /// At most once a second, or a series of failures would block the serial log.
    fn log_error(&mut self, error: EspErr, now: i64, mac: &Mac, channel: u8) {
        if connection_get_state() == ConnectionState::Connected
            && now - self.last_error_log_time > TX_ERROR_LOG_INTERVAL_MS
        {
            self.last_error_log_time = now;
            let peer_channel = comms_get_peer_channel(mac);
            loge!(
                TAG,
                "Error sending remote data: {}  - Channel: {}, Peer Channel: {}",
                error.0,
                channel,
                peer_channel
            );
        }
    }
}
fn transmitter_task() {
    logi!(TAG, "Registered TX callback");
    logi!(TAG, "TX task started");
    let mut transmitter = Transmitter::new();
    // If this task hangs, the board silently gets no more input, so the watchdog
    // restarts the remote.
    crate::boot::check(task::wdt_add());
    loop {
        task::wdt_reset();
        let input = remote_data();
        // Neutral while the user controls the menus.
        let input = if input_router_forwards_to_board() { input } else { RemoteData::default() };
        let wait_ms = transmitter.step(input);
        task::delay_ms(wait_ms);
        if TASK.should_exit() {
            break;
        }
    }
    logi!(TAG, "TX task ended");
    task::wdt_delete();
}

pub fn transmitter_start() -> EspResult {
    if TASK.is_running() {
        return TASK.already_running();
    }
    // The send path keeps the wrapped packets of the drivers on this stack.
    let config = TaskConfig { name: c"transmitter_task", stack: 4096, priority: 20, core: Some(0) };
    let result = comms_register_send_cb(Some(on_data_sent)).and_then(|()| TASK.start(config, transmitter_task));
    if result.is_err() {
        let _ = comms_register_send_cb(None);
    }
    result
}
pub fn transmitter_init() {
    crate::boot::check(transmitter_start());
}
pub fn transmitter_deinit() -> EspResult {
    if TASK.is_running() && TASK.stop().is_err() {
        loge!(TAG, "Transmitter task did not exit in time");
        return Err(EspErr::TIMEOUT);
    }
    let _ = comms_register_send_cb(None);
    Ok(())
}
