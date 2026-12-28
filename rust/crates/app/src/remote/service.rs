//! A permanent async task whose loop can be stopped and started again, like the C
//! tasks that are deleted and created. The loop always ends at a safe point.
use core::sync::atomic::{AtomicBool, Ordering::SeqCst};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use embassy_time::{Duration, with_timeout};
use pm_hal::{EspErr, EspResult};

pub struct Service {
    start: Signal<CriticalSectionRawMutex, ()>,
    ended: Signal<CriticalSectionRawMutex, ()>,
    running: AtomicBool,
    should_exit: AtomicBool,
}
impl Service {
    #[allow(clippy::new_without_default)]
    pub const fn new() -> Self {
        Service {
            start: Signal::new(),
            ended: Signal::new(),
            running: AtomicBool::new(false),
            should_exit: AtomicBool::new(false),
        }
    }
    /// Until the loop has ended, also while it stops.
    pub fn is_running(&self) -> bool {
        self.running.load(SeqCst)
    }
    /// Lets the loop run. Fine if it runs, an error while it stops.
    pub fn start(&self) -> EspResult {
        if self.is_running() {
            return if self.should_exit() { Err(EspErr::INVALID_STATE) } else { Ok(()) };
        }
        self.should_exit.store(false, SeqCst);
        self.running.store(true, SeqCst);
        self.ended.reset();
        self.start.signal(());
        Ok(())
    }
    /// Waits up to a second for the end of the loop. After a timeout it still counts
    /// as running. Only one task may call this at a time.
    pub async fn stop(&self) -> EspResult {
        self.should_exit.store(true, SeqCst);
        if self.is_running() {
            let _ = with_timeout(Duration::from_secs(1), self.ended.wait()).await;
        }
        if self.is_running() { Err(EspErr::TIMEOUT) } else { Ok(()) }
    }

    /// For the task: waits until the loop may run.
    pub async fn started(&self) {
        self.start.wait().await;
    }
    /// For the task: the loop must end now.
    pub fn should_exit(&self) -> bool {
        self.should_exit.load(SeqCst)
    }
    /// For the task: the loop has ended.
    pub fn ended(&self) {
        self.running.store(false, SeqCst);
        self.ended.signal(());
    }
    /// For tests, whose tasks end without notice.
    #[doc(hidden)]
    pub fn reset(&self) {
        self.running.store(false, SeqCst);
        self.should_exit.store(false, SeqCst);
        self.start.reset();
        self.ended.reset();
    }
}
