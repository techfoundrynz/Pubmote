//! Reads and changes the lights of the board: what to ask, and what the remote shows meanwhile.
use crate::protocol::{BoardLights, LightsChange, lights::*};

/// Until the first answer. An older version of the board does not know the request, so the remote gives up.
const FIRST_READ_INTERVAL_MS: i64 = 1000;
const FIRST_READS: u8 = 5;
/// Between two changes, and before an unanswered one is repeated.
const CHANGE_INTERVAL_MS: i64 = 100;
const CHANGE_REPEATS: u8 = 5;

pub struct Lights {
    /// 0: the open page does not show the lights.
    read_interval_ms: i64,
    /// The code of the board that all of this is about.
    secret: u32,
    /// Of the last request. An answer with another number is too old.
    sequence: u8,
    /// The last request, until its answer.
    sent: Option<LightsChange>,
    repeats: u8,
    /// What the board has not confirmed yet.
    wanted: LightsChange,
    board: Option<BoardLights>,
    last_request: Option<i64>,
    first_reads: u8,
    next_change: i64,
}
impl Lights {
    pub const fn new() -> Self {
        Lights {
            read_interval_ms: 0,
            secret: 0,
            sequence: 0,
            sent: None,
            repeats: 0,
            wanted: LightsChange { mask: 0, values: 0, riding: 0, idle: 0, status: 0 },
            board: None,
            last_request: None,
            first_reads: 0,
            next_change: 0,
        }
    }
    /// Forgets the board and all changes. The sequence goes on, so that a late answer is not taken for a new one.
    pub fn link_lost(&mut self) {
        let Lights { read_interval_ms, secret, sequence, .. } = *self;
        *self = Lights { read_interval_ms, secret, sequence, ..Self::new() };
    }
    /// For another page. 0 stops reading, but a last change still goes out.
    pub fn set_read_interval(&mut self, ms: i64) {
        (self.read_interval_ms, self.last_request) = (ms, None);
    }
    pub fn change(&mut self, change: &LightsChange) {
        if self.board.is_none() {
            return;
        }
        let wanted = &mut self.wanted;
        wanted.values = wanted.values & !change.mask | change.values & change.mask;
        if change.mask & RIDING != 0 {
            wanted.riding = change.riding;
        }
        if change.mask & IDLE != 0 {
            wanted.idle = change.idle;
        }
        if change.mask & STATUS != 0 {
            wanted.status = change.status;
        }
        wanted.mask |= change.mask;
    }
    /// The request that is due now, with its sequence number.
    pub fn next(&mut self, now: i64, secret: u32) -> Option<(u8, LightsChange)> {
        if self.secret != secret {
            self.link_lost();
            self.secret = secret;
        }
        if self.wanted.mask != 0 {
            if now < self.next_change {
                return None;
            }
            self.next_change = now + CHANGE_INTERVAL_MS;
            if self.sent == Some(self.wanted) {
                if self.repeats < CHANGE_REPEATS {
                    self.repeats += 1;
                    return Some((self.sequence, self.wanted));
                }
                (self.wanted, self.sent, self.last_request) = (LightsChange::default(), None, None);
            }
        }
        if self.wanted.mask == 0 {
            let first = self.board.is_none();
            let interval = if first { FIRST_READ_INTERVAL_MS } else { self.read_interval_ms };
            if self.read_interval_ms == 0
                || self.last_request.is_some_and(|at| now - at < interval)
                || first && self.first_reads == FIRST_READS
            {
                return None;
            }
            self.first_reads += first as u8;
        }
        self.sequence = self.sequence.wrapping_add(1);
        (self.sent, self.repeats) = (Some(self.wanted), 0);
        self.last_request = Some(now);
        Some((self.sequence, self.wanted))
    }
    pub fn received(&mut self, sequence: u8, lights: BoardLights) {
        if sequence != self.sequence || self.sent.is_none() {
            return;
        }
        // Without this, what the user changed after the request would be lost.
        if self.sent.take() == Some(self.wanted) {
            self.wanted = LightsChange::default();
        }
        self.board = Some(lights);
    }
    /// The state of the board, with the changes that it has not confirmed yet. `None` until its first answer.
    pub fn view(&self) -> Option<BoardLights> {
        let mut lights = self.board?;
        let LightsChange { mask, values, riding, idle, status } = self.wanted;
        let switches = mask & (ON | HIGH_BEAM);
        lights.flags = lights.flags & !switches | values & switches;
        if mask & RIDING != 0 {
            lights.riding = riding;
        }
        if mask & IDLE != 0 {
            lights.idle = idle;
        }
        if mask & STATUS != 0 {
            lights.status = status;
        }
        Some(lights)
    }
}
impl Default for Lights {
    fn default() -> Self {
        Self::new()
    }
}
