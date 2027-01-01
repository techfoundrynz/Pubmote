//! What the transmitter sends, and when.
use super::connection::ConnectionState;
use crate::input_types::RemoteData;

/// BLE: never send faster than this. The stack shares its buffers between both
/// directions, so sending more than the link can take also stops telemetry.
const BLE_MIN_SEND_INTERVAL_MS: i64 = 20;
/// How often unchanged data is sent while the link is up. The board counts us as
/// lost 1 s after the last packet, and with 500 ms two lost ones were enough.
const KEEPALIVE_INTERVAL_MS: i64 = 100;
/// BLE: pause after a failed write, so that the buffers can drain.
const BLE_BACKOFF_MS: i64 = 100;
const TX_ERROR_LOG_INTERVAL_MS: i64 = 1000;
/// ESP-NOW: without telemetry for this long, every pass sends.
const TELEMETRY_STALE_MS: i64 = 500;
const VERSION_RETRIES: u32 = 10;
const VERSION_RETRY_INTERVAL_MS: i64 = 500;

/// Compares bits, so -0.0 differs from 0.0 and a NaN equals itself.
fn same_bits(a: &RemoteData, b: &RemoteData) -> bool {
    let bits = |d: &RemoteData| (d.js_y.to_bits(), d.js_x.to_bits(), d.bt_c, d.bt_z, d.is_rev);
    bits(a) == bits(b)
}

/// What the transmitter sees at the start of a pass.
#[derive(Clone, Copy)]
pub struct Pass {
    pub now: i64,
    pub state: ConnectionState,
    pub is_ble: bool,
    /// Time of the last telemetry.
    pub last_updated: i64,
    pub vehicle_known: bool,
    /// Neutral while the board must not get the controls.
    pub input: RemoteData,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Send {
    Nothing,
    /// Nothing is due and the input has not changed, so another packet delays none.
    Spare,
    /// Our version and the request for the version of the receiver, instead of the
    /// input, so that at most two writes go out per pass.
    Version,
    Input,
}

pub struct Transmitter {
    rate_ms: i64,
    espnow_keepalive_ms: i64,
    last_send_time: i64,
    last_message: RemoteData,
    last_state: ConnectionState,
    should_emit_version: bool,
    version_retries_remaining: u32,
    last_version_request_time: i64,
    ble_backoff_until: i64,
    last_error_log_time: i64,
}
impl Transmitter {
    pub const fn new(rate_ms: u32) -> Self {
        Transmitter {
            rate_ms: rate_ms as i64,
            espnow_keepalive_ms: KEEPALIVE_INTERVAL_MS,
            last_send_time: 0,
            last_message: RemoteData { js_y: 0.0, js_x: 0.0, bt_c: false, bt_z: false, is_rev: false },
            last_state: ConnectionState::Disconnected,
            should_emit_version: false,
            version_retries_remaining: 0,
            last_version_request_time: 0,
            ble_backoff_until: 0,
            last_error_log_time: 0,
        }
    }
    /// For the comparison with recordings of older firmware, which used 500 ms.
    pub const fn with_espnow_keepalive(self, espnow_keepalive_ms: i64) -> Self {
        Transmitter { espnow_keepalive_ms, ..self }
    }
    /// The task starts again. Only the time of the last send is kept.
    pub fn restart(&mut self, state: ConnectionState) {
        let Transmitter { last_send_time, espnow_keepalive_ms, .. } = *self;
        *self =
            Transmitter { last_send_time, espnow_keepalive_ms, last_state: state, ..Self::new(self.rate_ms as u32) };
    }
    pub fn next(&mut self, pass: &Pass) -> Send {
        let &Pass { now, state, is_ble, last_updated, vehicle_known, input } = pass;
        let connected = state == ConnectionState::Connected;

        if connected && self.last_state != ConnectionState::Connected {
            self.should_emit_version = true;
            self.version_retries_remaining = VERSION_RETRIES;
            self.last_version_request_time = now;
        } else if connected
            && !vehicle_known
            && !self.should_emit_version
            // Counts from the request, not from the send, or every pass that has to
            // wait for its turn would use up a retry.
            && self.version_retries_remaining > 0
            && now - self.last_version_request_time > VERSION_RETRY_INTERVAL_MS
        {
            self.should_emit_version = true;
            self.version_retries_remaining -= 1;
            self.last_version_request_time = now;
        }

        let data_changed = !same_bits(&input, &self.last_message);
        let since_send = now - self.last_send_time;
        let wait = if state == ConnectionState::Disconnected {
            self.last_send_time = now;
            true
        } else if is_ble {
            let interval = if data_changed { BLE_MIN_SEND_INTERVAL_MS } else { KEEPALIVE_INTERVAL_MS };
            now < self.ble_backoff_until || since_send < interval
        } else {
            // ESP-NOW: skip unchanged data only while telemetry flows. During a search
            // the receiver stays 200 ms per channel and the board answers only when it
            // hears us, so every pass must send. The same when telemetry stalls, to
            // recover before the link counts as lost.
            let link_settled = connected && now - last_updated <= TELEMETRY_STALE_MS;
            link_settled && !data_changed && since_send < self.espnow_keepalive_ms
        };
        match (wait, self.should_emit_version) {
            (true, _) if connected && !data_changed && now >= self.ble_backoff_until => Send::Spare,
            (true, _) => Send::Nothing,
            (_, true) => Send::Version,
            _ => Send::Input,
        }
    }
    /// The version went out. Also call it after an error: [`Self::next`] repeats the request while the type of the
    /// vehicle is unknown.
    pub fn version_sent(&mut self, pass: &Pass) {
        self.should_emit_version = false;
        self.last_send_time = pass.now;
    }
    pub fn input_sent(&mut self, pass: &Pass) {
        self.last_message = pass.input;
        self.last_send_time = pass.now;
    }
    /// An ESP-NOW frame did not reach the board: the next pass sends the input, even if it has not changed.
    pub fn frame_lost(&mut self) {
        self.last_send_time -= self.espnow_keepalive_ms;
    }
    /// Returns true if the error should be logged: at most once a second, or a series
    /// of failures would fill the log.
    pub fn input_failed(&mut self, pass: &Pass) -> bool {
        if pass.is_ble {
            self.ble_backoff_until = pass.now + BLE_BACKOFF_MS;
        }
        let log =
            pass.state == ConnectionState::Connected && pass.now - self.last_error_log_time > TX_ERROR_LOG_INTERVAL_MS;
        if log {
            self.last_error_log_time = pass.now;
        }
        log
    }
    /// Ends the pass at the time `now`. Returns the ticks to wait before the next one.
    pub fn finish(&mut self, pass: &Pass, failed: bool, now: i64) -> u32 {
        self.last_state = pass.state;
        // A lost ESP-NOW frame gains from a quick retry. A failed BLE write means full
        // buffers, so a retry would make it worse.
        let fast_retry = failed && !pass.is_ble && pass.state == ConnectionState::Connected;
        let target_rate = if fast_retry { self.rate_ms / 4 } else { self.rate_ms };
        let elapsed = now - pass.now;
        if (0..target_rate).contains(&elapsed) { (target_rate - elapsed) as u32 } else { 1 }
    }
}
