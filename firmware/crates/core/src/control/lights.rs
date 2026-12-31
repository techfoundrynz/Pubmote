//! Reads and changes the lights of the board: what to ask, and what the page shows meanwhile.
use crate::protocol::{BoardLights, LightsChange, lights::*};

const READ_INTERVAL_MS: i64 = 1000;
/// Between two changes, and before an unanswered one is repeated.
const CHANGE_INTERVAL_MS: i64 = 100;
const CHANGE_REPEATS: u8 = 5;
const NO_ANSWER_MS: i64 = 3000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LightsView {
    Reading,
    /// The board does not know the request.
    NoAnswer,
    Known(BoardLights),
}

pub struct Lights {
    open: bool,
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
    next_read: i64,
    next_change: i64,
    unanswered_since: Option<i64>,
}
impl Lights {
    pub const fn new() -> Self {
        Lights {
            open: false,
            secret: 0,
            sequence: 0,
            sent: None,
            repeats: 0,
            wanted: LightsChange { mask: 0, values: 0, riding: 0, idle: 0 },
            board: None,
            next_read: 0,
            next_change: 0,
            unanswered_since: None,
        }
    }
    /// Forgets the board and all changes. The sequence goes on, so that a late answer is not taken for a new one.
    pub fn link_lost(&mut self) {
        *self = Lights { open: self.open, secret: self.secret, sequence: self.sequence, ..Self::new() };
    }
    /// Reads while the page is open. A last change still goes out after it was closed.
    pub fn set_open(&mut self, open: bool) {
        self.open = open;
        (self.board, self.next_read, self.unanswered_since) = (None, 0, None);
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
                (self.wanted, self.sent, self.next_read) = (LightsChange::default(), None, now);
            }
        }
        if self.wanted.mask == 0 && (!self.open || now < self.next_read) {
            return None;
        }
        self.sequence = self.sequence.wrapping_add(1);
        (self.sent, self.repeats) = (Some(self.wanted), 0);
        self.next_read = now + READ_INTERVAL_MS;
        self.unanswered_since.get_or_insert(now);
        Some((self.sequence, self.wanted))
    }
    pub fn received(&mut self, sequence: u8, lights: BoardLights) {
        self.unanswered_since = None;
        if sequence != self.sequence || self.sent.is_none() {
            return;
        }
        // Without this, what the user changed after the request would be lost.
        if self.sent.take() == Some(self.wanted) {
            self.wanted = LightsChange::default();
        }
        self.board = Some(lights);
    }
    /// The state of the board, with the changes that it has not confirmed yet.
    pub fn view(&self, now: i64) -> LightsView {
        if self.unanswered_since.is_some_and(|since| now - since >= NO_ANSWER_MS) {
            return LightsView::NoAnswer;
        }
        let Some(mut lights) = self.board else { return LightsView::Reading };
        let LightsChange { mask, values, riding, idle } = self.wanted;
        let switches = mask & (ON | HIGH_BEAM);
        lights.flags = lights.flags & !switches | values & switches;
        if mask & RIDING != 0 {
            lights.riding = riding;
        }
        if mask & IDLE != 0 {
            lights.idle = idle;
        }
        LightsView::Known(lights)
    }
}
impl Default for Lights {
    fn default() -> Self {
        Self::new()
    }
}
