//! How long the last stick value may stand in for failed ADC reads.

/// ADC2 reads can fail briefly while the radio is busy. Longer than this is stale.
const STALE_MS: i64 = 200;

/// Tracks failed reads of one stick axis, so an old value is not sent forever.
#[derive(Default)]
pub struct StickGuard {
    failing_since_ms: Option<i64>,
}
impl StickGuard {
    pub fn read_ok(&mut self) {
        self.failing_since_ms = None;
    }
    /// Reports a failed read. Returns true while the last value may still be held. After that the axis
    /// must be neutral until a read succeeds.
    #[must_use]
    pub fn read_failed(&mut self, now_ms: i64) -> bool {
        now_ms - *self.failing_since_ms.get_or_insert(now_ms) < STALE_MS
    }
}
