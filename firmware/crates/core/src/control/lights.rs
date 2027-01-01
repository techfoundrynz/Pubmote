//! Reads and changes the lights of the board: what to ask, and what the remote shows meanwhile.
use crate::{
    control::reads::Reads,
    protocol::{BoardLights, LightsChange, lights::*},
};

/// Between two changes, and before an unanswered one is repeated.
const CHANGE_INTERVAL_MS: i64 = 100;
const CHANGE_REPEATS: u8 = 5;

pub struct Lights {
    reads: Reads,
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
    next_change: i64,
}
impl Lights {
    pub const fn new() -> Self {
        Lights {
            reads: Reads::new(),
            secret: 0,
            sequence: 0,
            sent: None,
            repeats: 0,
            wanted: LightsChange { mask: 0, values: 0, riding: 0, idle: 0, status: 0 },
            board: None,
            next_change: 0,
        }
    }
    /// Forgets the board and all changes. The sequence goes on, so that a late answer is not taken for a new one.
    pub fn link_lost(&mut self) {
        let Lights { mut reads, secret, sequence, .. } = *self;
        reads.restart();
        *self = Lights { reads, secret, sequence, ..Self::new() };
    }
    /// For another page. 0 stops reading, but a last change still goes out.
    pub fn set_read_interval(&mut self, ms: i64) {
        self.reads.set_interval(ms);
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
                (self.wanted, self.sent, self.reads.last) = (LightsChange::default(), None, None);
            }
        }
        if self.wanted.mask == 0 && !self.reads.due(now, self.board.is_some()) {
            return None;
        }
        self.sequence = self.sequence.wrapping_add(1);
        (self.sent, self.repeats) = (Some(self.wanted), 0);
        self.reads.last = Some(now);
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
