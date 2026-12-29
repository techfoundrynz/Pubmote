pub use crate::ticks::{Periodic, delay_ticks};
use esp_hal::time::{Duration, Instant};

/// Microseconds since boot.
#[esp_hal::ram]
pub fn now_us() -> i64 {
    Instant::now().duration_since_epoch().as_micros() as i64
}
pub fn now_ms() -> i64 {
    now_us() / 1000
}
/// Busy wait.
pub fn delay_us(us: u32) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_micros(us as u64) {}
}
