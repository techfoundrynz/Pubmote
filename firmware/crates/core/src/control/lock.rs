//! Locks and unlocks the board, asks for the state of its lock, and says what the user should see of it.
use crate::{
    control::reads::Reads,
    protocol::lock::{Change::StopAlarm, *},
};

const READ_MS: i64 = 5000;
/// An alarm must not take long to get here.
const LOCKED_READ_MS: i64 = 1000;

const REPEAT_MS: i64 = 200;
/// The board itself tries for 3 s, and does not answer meanwhile.
const GIVE_UP_MS: i64 = 4000;

c_enum! {
    /// What covers the other pages.
    pub enum LockPage {
        None = 0, Locked = 1, Alarm = 2,
        /// There was an alarm, and the board is out of reach.
        Gone = 3,
        /// Refloat is disabled, but not by the lock. Not from [`Lock::page`].
        Disabled = 4,
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Alarm {
    None,
    On,
    /// It has ended, and the user has not reacted.
    Over,
}

impl Change {
    /// What the board is then, if this changes it.
    fn locks(self) -> Option<bool> {
        match self {
            Change::Lock => Some(true),
            Change::Unlock => Some(false),
            StopAlarm => None,
        }
    }
}

pub struct Lock {
    reads: Reads,
    /// The code of the board that all of this is about.
    secret: u32,
    /// Of the last request. An answer with another number is too old.
    sequence: u8,
    state: Option<u8>,
    /// What the user wants, until the board has answered.
    wanted: Option<Change>,
    /// The time of its first request.
    started: Option<i64>,
    next_send: i64,
    failed: Option<bool>,
    alarm: Alarm,
    /// The user has closed the page of the locked board.
    closed: bool,
    warned: bool,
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
            alarm: Alarm::None,
            closed: false,
            warned: false,
        }
    }
    /// Forgets all but what the user has seen. The sequence goes on, so that a late answer is not taken for a new one.
    pub fn link_lost(&mut self) {
        let Lock { mut reads, secret, sequence, closed, .. } = *self;
        reads.restart();
        let alarm = if self.alarm == Alarm::On { Alarm::Over } else { self.alarm };
        *self = Lock { reads, secret, sequence, alarm, closed, ..Self::new() };
    }
    /// Reads at once, and from then on.
    pub fn page_opened(&mut self) {
        self.reads.set_interval(if self.state.is_some_and(is_locked) { LOCKED_READ_MS } else { READ_MS });
    }
    pub fn page(&self) -> LockPage {
        match (self.alarm, self.state) {
            (Alarm::On, _) => LockPage::Alarm,
            (Alarm::Over, Some(state)) if is_locked(state) => LockPage::Locked,
            (Alarm::Over, _) => LockPage::Gone,
            (Alarm::None, Some(state)) if is_locked(state) && !self.closed => LockPage::Locked,
            _ => LockPage::None,
        }
    }
    /// Since the user has last reacted.
    pub fn had_alarm(&self) -> bool {
        self.alarm == Alarm::Over
    }
    /// The user has not reacted yet.
    pub fn is_ringing(&self) -> bool {
        self.alarm == Alarm::On && !self.changing()
    }
    /// The user closes the page. That of an alarm turns into that of the locked board. The board stops its alarm, and
    /// forgets one that is over.
    pub fn close_page(&mut self) {
        if self.alarm != Alarm::None && self.state.is_some_and(is_locked) && !self.changing() {
            (self.wanted, self.started) = (Some(StopAlarm), None);
        }
        self.closed = self.alarm != Alarm::On;
        self.alarm = Alarm::None;
    }
    /// Once after each warning of the board.
    pub fn take_warned(&mut self) -> bool {
        core::mem::take(&mut self.warned)
    }
    /// The state of the board. `None` until its first answer.
    pub fn state(&self) -> Option<u8> {
        self.state
    }
    pub fn changing(&self) -> bool {
        matches!(self.wanted, Some(Change::Lock | Change::Unlock))
    }
    /// Locks an unlocked board and the other way round.
    pub fn toggle(&mut self) {
        if let Some(state) = self.state
            && !self.changing()
        {
            (self.wanted, self.started, self.failed) =
                (Some(if is_locked(state) { Change::Unlock } else { Change::Lock }), None, None);
        }
    }
    /// Once after each change that did not work: what the user wanted.
    pub fn take_failed(&mut self) -> Option<bool> {
        self.failed.take()
    }
    /// The request that is due now, with its sequence number.
    pub fn next(&mut self, now: i64, secret: u32) -> Option<(u8, Option<Change>)> {
        if self.secret != secret {
            self.link_lost();
            (self.secret, self.alarm, self.closed) = (secret, Alarm::None, false);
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
            self.reads.last = None;
            self.failed = self.wanted.take().and_then(Change::locks);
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
        let before = self.state.replace(state);
        // Without a start, this is still the answer to a reading.
        let done = self.started.take().and_then(|_| self.wanted.take());
        self.reads.interval_ms = if is_locked(state) { LOCKED_READ_MS } else { READ_MS };
        self.warned = state == MOVED && matches!(before, Some(LOCKED | AFTER_ALARM));
        self.alarm = match self.alarm {
            _ if !is_locked(state) && state != NO_VEHICLE => Alarm::None,
            _ if state == ALARM && self.wanted != Some(StopAlarm) => Alarm::On,
            Alarm::On => Alarm::Over,
            _ if state == AFTER_ALARM && !self.closed => Alarm::Over,
            alarm => alarm,
        };
        self.closed &= (is_locked(state) || state == NO_VEHICLE) && self.alarm != Alarm::On;
        if let Some(on) = done.and_then(Change::locks)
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
    matches!(state, LOCKED | MOVED | ALARM | AFTER_ALARM)
}
