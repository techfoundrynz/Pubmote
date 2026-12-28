//! A task that is asked to stop and ends at a safe point of its loop. It must
//! never be killed: it could hold the channel lock or a driver lock.
use alloc::boxed::Box;
use core::sync::atomic::{AtomicBool, Ordering::SeqCst};
use pm_hal::{
    EspErr, EspResult,
    task::{self, PsramStack, TaskConfig},
};

pub struct Worker {
    running: AtomicBool,
    should_exit: AtomicBool,
}
impl Worker {
    #[allow(clippy::new_without_default)]
    pub const fn new() -> Self {
        Worker { running: AtomicBool::new(false), should_exit: AtomicBool::new(false) }
    }
    /// Until its loop has ended, also while it stops.
    pub fn is_running(&self) -> bool {
        self.running.load(SeqCst)
    }
    /// The body must return soon once this is true.
    pub fn should_exit(&self) -> bool {
        self.should_exit.load(SeqCst)
    }
    /// The answer to a start request while the worker runs.
    pub fn already_running(&self) -> EspResult {
        if self.should_exit() { Err(EspErr::INVALID_STATE) } else { Ok(()) }
    }
    pub fn start(&'static self, config: TaskConfig, body: fn()) -> EspResult {
        self.launch(body, |run| task::spawn(config, run).map(drop))
    }
    /// The same with a stack in PSRAM.
    pub fn start_on(&'static self, stack: &'static PsramStack, config: TaskConfig, body: fn()) -> EspResult {
        self.launch(body, |run| stack.spawn(config, run).map(drop))
    }
    fn launch(&'static self, body: fn(), spawn: impl FnOnce(Box<dyn FnOnce() + Send>) -> EspResult) -> EspResult {
        self.should_exit.store(false, SeqCst);
        self.running.store(true, SeqCst);
        let run = move || {
            body();
            self.running.store(false, SeqCst);
        };
        spawn(Box::new(run)).map_err(|_| {
            self.running.store(false, SeqCst);
            EspErr::NO_MEM
        })
    }
    /// Waits up to a second. After a timeout the worker still counts as running.
    pub fn stop(&self) -> EspResult {
        self.should_exit.store(true, SeqCst);
        for _ in 0..200 {
            if !self.is_running() {
                break;
            }
            task::delay_ms(5);
        }
        if self.is_running() { Err(EspErr::TIMEOUT) } else { Ok(()) }
    }
}
