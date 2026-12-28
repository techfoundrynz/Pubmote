//! When the link counts as up, stale or lost (`connection_task` in connection.c).
c_enum! { pub enum ConnectionState { Disconnected = 0, Connecting = 1, Connected = 2, Reconnecting = 3, } }
c_enum! { pub enum PairingState { Unpaired = 0, Pairing = 1, Pending = 2, Paired = 3, } }

pub const CONNECTION_TIMER_DELAY_MS: u32 = 20;
const RECONNECTING_DURATION_MS: i64 = 1000;
const TIMEOUT_DURATION_MS: i64 = 30000;

impl ConnectionState {
    pub fn name(self) -> &'static str {
        match self {
            ConnectionState::Disconnected => "DISCONNECTED",
            ConnectionState::Connecting => "CONNECTING",
            ConnectionState::Connected => "CONNECTED",
            ConnectionState::Reconnecting => "RECONNECTING",
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LinkEvent {
    /// No telemetry for this long: go to RECONNECTING.
    Stale { data_gap_ms: i64 },
    /// Telemetry flows: go to CONNECTED.
    Up,
    /// Go to DISCONNECTED and stop the driver, or BLE would dial on by itself.
    GiveUp,
}
/// `since`: time of the last state change. `last_updated`: time of the last
/// telemetry, 0 for none.
pub fn check_link(state: ConnectionState, now: i64, since: i64, last_updated: i64) -> Option<LinkEvent> {
    let data_gap_ms = now - last_updated;
    let timed_out = now - since > TIMEOUT_DURATION_MS;
    match state {
        // Final on purpose: the remote connects once at boot, and then only when the
        // user asks for it.
        ConnectionState::Disconnected => None,
        ConnectionState::Connected => {
            (data_gap_ms > RECONNECTING_DURATION_MS).then_some(LinkEvent::Stale { data_gap_ms })
        }
        ConnectionState::Connecting | ConnectionState::Reconnecting if timed_out => Some(LinkEvent::GiveUp),
        ConnectionState::Connecting if last_updated <= 0 => None,
        ConnectionState::Connecting | ConnectionState::Reconnecting => {
            (data_gap_ms < RECONNECTING_DURATION_MS).then_some(LinkEvent::Up)
        }
    }
}
