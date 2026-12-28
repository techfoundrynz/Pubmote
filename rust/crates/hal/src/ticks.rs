//! Waits that keep FreeRTOS timing: it counts whole 1 ms ticks.
use embassy_time::{Instant, Timer};

fn now_tick() -> u64 {
    Instant::now().as_micros() / 1000
}
async fn until_tick(tick: u64) {
    Timer::at(Instant::from_micros(tick * 1000)).await
}
/// `vTaskDelay(ticks)`: ends at the start of tick now + `ticks`, so up to 1 ms early. 0 only yields.
pub async fn delay_ticks(ticks: u32) {
    if ticks == 0 {
        embassy_futures::yield_now().await
    } else {
        until_tick(now_tick() + ticks as u64).await
    }
}
/// `xTaskDelayUntil`: a loop with a fixed rate.
pub struct Periodic {
    last: u64,
    period: u32,
}
impl Periodic {
    pub fn new(period_ticks: u32) -> Self {
        Periodic { last: now_tick(), period: period_ticks }
    }
    /// Waits for the next period. Returns false, without a wait, if it had already passed. Missed
    /// periods are caught up, as in FreeRTOS.
    pub async fn wait(&mut self) -> bool {
        self.last += self.period as u64;
        let early = self.last > now_tick();
        if early {
            until_tick(self.last).await
        }
        early
    }
}
