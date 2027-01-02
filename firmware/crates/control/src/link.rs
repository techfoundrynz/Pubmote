//! How well packets get through to the board, for the About page and the diagnostics.
use crate::connection::ConnectionState;
use pm_hal::{sync::Critical, time::now_us};

/// Since the remote last connected. A dropout in between still counts.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LinkStats {
    pub delivered: u32,
    /// The radio gave up after all its retries.
    pub lost: u32,
    /// How long the last packets took on average, with all retries. 0 without any.
    pub send_us: u32,
}
struct State {
    connected: bool,
    started_us: i64,
    stats: LinkStats,
}
const NONE: LinkStats = LinkStats { delivered: 0, lost: 0, send_us: 0 };
static STATE: Critical<State> = Critical::new(State { connected: false, started_us: 0, stats: NONE });

pub fn link_stats() -> LinkStats {
    STATE.with(|s| s.stats)
}
/// Call it before each packet. Packets of a search for the board do not count.
pub(crate) fn link_sending(state: ConnectionState) {
    let now = now_us();
    STATE.with(|s| {
        if state == ConnectionState::Connecting {
            s.stats = NONE;
        }
        s.connected = state == ConnectionState::Connected;
        s.started_us = now;
    });
}
/// Runs on the radio task.
pub(crate) fn link_sent(success: bool) {
    let now = now_us();
    STATE.with(|s| {
        if !s.connected {
            return;
        }
        if success {
            s.stats.delivered += 1;
        } else {
            s.stats.lost += 1;
        }
        let took = (now - s.started_us).clamp(1, 1_000_000) as u32;
        // Follows about the last 16 packets.
        s.stats.send_us = if s.stats.send_us == 0 { took } else { (s.stats.send_us * 15 + took).div_ceil(16) };
    });
}
/// For tests: the state after a restart.
#[cfg(not(target_os = "none"))]
pub(crate) fn reset() {
    STATE.with(|s| *s = State { connected: false, started_us: 0, stats: NONE });
}
