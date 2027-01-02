//! Locks and unlocks the board, and asks for the state of its lock.
use crate::{control::reads::Reads, protocol::lock::*};

const REPEAT_MS: i64 = 200;
/// The board itself tries for 3 s, and does not answer meanwhile.
const GIVE_UP_MS: i64 = 4000;

pub struct Lock {
    reads: Reads,
    /// The code of the board that all of this is about.
    secret: u32,
    /// Of the last request. An answer with another number is too old.
    sequence: u8,
    state: Option<u8>,
    /// What the user wants, until the board has answered.
    wanted: Option<bool>,
    /// The time of its first request.
    started: Option<i64>,
    next_send: i64,
    failed: Option<bool>,
}
impl Lock {
    pub const fn new() -> Self {
        Lock {
            reads: Reads::new(),
            secret: 0,
            sequence: 0,
            state: None,
            wanted: None,
            started: None,
            next_send: 0,
            failed: None,
        }
    }
    /// Forgets the board. The sequence goes on, so that a late answer is not taken for a new one.
    pub fn link_lost(&mut self) {
        let Lock { mut reads, secret, sequence, .. } = *self;
        reads.restart();
        *self = Lock { reads, secret, sequence, ..Self::new() };
    }
    /// For another page. 0 stops reading, but a wanted change still goes out.
    pub fn set_read_interval(&mut self, ms: i64) {
        self.reads.set_interval(ms);
    }
    /// The state of the board. `None` until its first answer.
    pub fn state(&self) -> Option<u8> {
        self.state
    }
    pub fn changing(&self) -> bool {
        self.wanted.is_some()
    }
    /// Locks an unlocked board and the other way round.
    pub fn toggle(&mut self) {
        if let Some(state) = self.state
            && !self.changing()
        {
            (self.wanted, self.started, self.failed) = (Some(!is_locked(state)), None, None);
        }
    }
    /// Once after each change that did not work: what the user wanted.
    pub fn take_failed(&mut self) -> Option<bool> {
        self.failed.take()
    }
    /// The request that is due now, with its sequence number.
    pub fn next(&mut self, now: i64, secret: u32) -> Option<(u8, Option<bool>)> {
        if self.secret != secret {
            self.link_lost();
            self.secret = secret;
        }
        if self.wanted.is_some() {
            if self.started.is_none() {
                self.sequence = self.sequence.wrapping_add(1);
                (self.started, self.next_send) = (Some(now), now);
            }
            if self.started.is_some_and(|at| now - at < GIVE_UP_MS) {
                if now < self.next_send {
                    return None;
                }
                self.next_send = now + REPEAT_MS;
                return Some((self.sequence, self.wanted));
            }
            (self.failed, self.reads.last) = (self.wanted.take(), None);
        }
        if !self.reads.due(now, self.state.is_some()) {
            return None;
        }
        self.sequence = self.sequence.wrapping_add(1);
        Some((self.sequence, None))
    }
    pub fn received(&mut self, sequence: u8, state: u8) {
        if sequence != self.sequence {
            return;
        }
        self.state = Some(state);
        // Without a start, this is still the answer to a reading.
        if self.started.take().is_some()
            && let Some(on) = self.wanted.take()
            && is_locked(state) != on
        {
            self.failed = Some(on);
        }
    }
}
impl Default for Lock {
    fn default() -> Self {
        Self::new()
    }
}
pub fn is_locked(state: u8) -> bool {
    matches!(state, LOCKED | MOVED | ALARM)
}
