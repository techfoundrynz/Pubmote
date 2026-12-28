//! The sweep through the ESP-NOW channels (`receiver_task` in receiver.c).
use super::connection::ConnectionState;

pub const RECEIVER_TASK_DELAY_MS: u32 = 5;
const CHANNEL_HOP_INTERVAL_MS: u32 = 200;
/// Stay this long on the saved channel after a lost connection. Then sweep: the
/// board may have moved, e.g. because its Wi-Fi joined an access point.
const RECONNECT_HOP_GRACE_MS: i64 = 3000;
const NUM_AVAIL_WIFI_CHANNELS: u8 = 14;

/// True while the board has to be searched on other channels.
pub fn must_sweep(state: ConnectionState, is_pairing: bool, now: i64, last_updated: i64) -> bool {
    is_pairing
        || state == ConnectionState::Connecting
        || (state == ConnectionState::Reconnecting && now - last_updated > RECONNECT_HOP_GRACE_MS)
}

#[derive(Default)]
pub struct Sweep {
    waited_ms: u32,
    /// Not the saved channel: one that the radio refuses must not stop the sweep.
    cursor: u8,
}
impl Sweep {
    /// A packet came in this pass.
    pub fn received(&mut self) {
        self.waited_ms = 0;
    }
    /// A pass without a packet. Returns the channel to go to.
    pub fn idle(&mut self, sweep: bool, saved_channel: impl FnOnce() -> u8) -> Option<u8> {
        if !sweep {
            *self = Sweep::default();
            return None;
        }
        if self.waited_ms <= CHANNEL_HOP_INTERVAL_MS {
            self.waited_ms += RECEIVER_TASK_DELAY_MS;
            return None;
        }
        if self.cursor == 0 {
            self.cursor = saved_channel();
        }
        self.cursor = self.cursor % NUM_AVAIL_WIFI_CHANNELS + 1;
        self.waited_ms = 0;
        Some(self.cursor)
    }
}
