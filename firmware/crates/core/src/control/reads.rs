//! When to ask the board for something that the open page shows.

/// Until the first answer. An older version of the board does not know the request, so the remote gives up.
const FIRST_INTERVAL_MS: i64 = 1000;
const FIRST_READS: u8 = 5;

#[derive(Clone, Copy)]
pub struct Reads {
    /// 0: the open page does not need it.
    pub interval_ms: i64,
    /// The time of the last request on this page.
    pub last: Option<i64>,
    first_reads: u8,
}
impl Reads {
    pub const fn new() -> Self {
        Reads { interval_ms: 0, last: None, first_reads: 0 }
    }
    /// For another page.
    pub fn set_interval(&mut self, ms: i64) {
        (self.interval_ms, self.last) = (ms, None);
    }
    /// For another connection.
    pub fn restart(&mut self) {
        *self = Reads { interval_ms: self.interval_ms, ..Self::new() };
    }
    /// If so, the request must go out now.
    pub fn due(&mut self, now: i64, answered: bool) -> bool {
        let interval = if answered { self.interval_ms } else { FIRST_INTERVAL_MS };
        if self.interval_ms == 0
            || self.last.is_some_and(|at| now - at < interval)
            || !answered && self.first_reads == FIRST_READS
        {
            return false;
        }
        self.first_reads += !answered as u8;
        self.last = Some(now);
        true
    }
}
impl Default for Reads {
    fn default() -> Self {
        Self::new()
    }
}
