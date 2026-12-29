use super::time;
use crate::{EspResult, FOREVER};
use alloc::{string::ToString, sync::Arc, vec::Vec};
use core::ffi::CStr;
use std::{
    cell::RefCell,
    sync::{Condvar, Mutex},
    time::{Duration, Instant},
};

#[derive(Default)]
struct Signal {
    count: Mutex<u32>,
    changed: Condvar,
}
/// A running task. Copies refer to the same task.
#[derive(Clone)]
pub struct TaskHandle(Arc<Signal>);

std::thread_local! { static CURRENT: RefCell<TaskHandle> = RefCell::new(TaskHandle(Default::default())); }

/// How to create a task. Stack sizes are in bytes.
#[derive(Clone, Copy)]
pub struct TaskConfig {
    pub name: &'static CStr,
    pub stack: u32,
    pub priority: u32,
    /// `None` lets the scheduler choose the core.
    pub core: Option<u32>,
}
/// Runs `body` on a new task with an internal-RAM stack. The task ends when
/// `body` returns.
pub fn spawn(config: TaskConfig, body: impl FnOnce() + Send + 'static) -> EspResult<TaskHandle> {
    let handle = TaskHandle(Default::default());
    let own = handle.clone();
    std::thread::Builder::new()
        .name(config.name.to_str().unwrap().to_string())
        .stack_size(8 << 20)
        .spawn(move || {
            CURRENT.with(|c| *c.borrow_mut() = own);
            body()
        })
        .unwrap();
    Ok(handle)
}
/// A stack in PSRAM that is allocated once and reused, for tasks that never
/// write flash or enter deep sleep. Falls back to an internal stack.
pub struct PsramStack(());
impl PsramStack {
    #[allow(clippy::new_without_default)]
    pub const fn new() -> Self {
        PsramStack(())
    }
    /// The previous task on this stack must have ended.
    pub fn spawn(&'static self, config: TaskConfig, body: impl FnOnce() + Send + 'static) -> EspResult<TaskHandle> {
        spawn(config, body)
    }
}
impl TaskHandle {
    pub fn notify(&self) {
        *self.0.count.lock().unwrap() += 1;
        self.0.changed.notify_all();
    }
    pub fn notify_from_isr(&self) {
        self.notify();
    }
    /// Lowest free stack so far, in bytes.
    pub fn stack_high_water(&self) -> u32 {
        0
    }
}
/// The host cannot measure its stacks. This is an example.
pub fn stack_use() -> Vec<crate::StackUse> {
    std::vec![crate::StackUse { name: c"ui", size: 33_792, unused: 18_960 }]
}
impl PartialEq for TaskHandle {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
/// The lowest address that the calling thread may use for its stack. 0 if it is not known, as here.
pub fn stack_end() -> usize {
    0
}
pub fn current() -> TaskHandle {
    CURRENT.with(|c| c.borrow().clone())
}
/// Waits for a notification of this task, clears
/// the count and returns it (0 on timeout). With a manual clock a timed wait
/// moves the clock instead of blocking.
pub fn notify_take(timeout_ms: u32) -> u32 {
    let own = current();
    let mut count = own.0.count.lock().unwrap();
    if *count == 0 && timeout_ms > 0 {
        if timeout_ms != FOREVER && time::fake::is_manual() {
            drop(count);
            time::fake::advance_ms(timeout_ms as u64);
            count = own.0.count.lock().unwrap();
        } else {
            let until = (timeout_ms != FOREVER).then(|| Instant::now() + Duration::from_millis(timeout_ms as u64));
            while *count == 0 {
                let left = until.map(|u| u.saturating_duration_since(Instant::now()));
                match left {
                    Some(d) if d.is_zero() => break,
                    Some(d) => count = own.0.changed.wait_timeout(count, d).unwrap().0,
                    None => count = own.0.changed.wait(count).unwrap(),
                }
            }
        }
    }
    core::mem::take(&mut *count)
}
/// Waits. Moves a manual clock.
pub fn delay_ms(ms: u32) {
    if !time::fake::advance_ms(ms as u64) {
        std::thread::sleep(Duration::from_millis(ms as u64));
    } else {
        std::thread::yield_now();
    }
}
/// Fixed-rate loop helper.
pub struct Interval {
    next: i64,
    period_ms: u32,
}
impl Interval {
    pub fn new(period_ms: u32) -> Self {
        Interval { next: time::now_ms(), period_ms }
    }
    /// Waits for the next period. Returns false if it had already passed.
    pub fn wait(&mut self) -> bool {
        self.next += self.period_ms as i64;
        let left = self.next - time::now_ms();
        if left > 0 {
            delay_ms(left as u32);
        }
        left > 0
    }
}
/// A running task by its name. The fake knows none.
pub fn find(_name: &CStr) -> Option<TaskHandle> {
    None
}

/// Adds the calling thread to the task watchdog. Async tasks use [`Wdt`].
pub fn wdt_add() -> EspResult {
    Ok(())
}
/// Feeds the entry of the calling thread, if it has one.
pub fn wdt_reset() {}
pub fn wdt_delete() {}

static WATCHDOGS: Mutex<Vec<(&'static CStr, i64)>> = Mutex::new(Vec::new());
/// An entry in the task watchdog. The holder must call [`feed`](Wdt::feed) at least every 5 s, or the
/// remote restarts. Dropping it ends the supervision.
pub struct Wdt(&'static CStr);
impl Wdt {
    pub fn new(name: &'static CStr) -> Self {
        WATCHDOGS.lock().unwrap().push((name, time::now_ms()));
        Wdt(name)
    }
    /// The fake panics here when the last call was more than 5 s ago.
    pub fn feed(&self) {
        let now = time::now_ms();
        let mut all = WATCHDOGS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((name, last)) = all.iter_mut().find(|(name, _)| *name == self.0) {
            assert!(now - *last <= 5000, "task watchdog: {name:?} was late by {} ms", now - *last - 5000);
            *last = now;
        }
    }
}
impl Drop for Wdt {
    fn drop(&mut self) {
        let mut all = WATCHDOGS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(index) = all.iter().position(|(name, _)| *name == self.0) {
            all.remove(index);
        }
    }
}
pub mod fake {
    use super::*;
    pub fn reset() {
        WATCHDOGS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
    /// The names and the last sign of life (ms) of all watchdog entries.
    pub fn watchdogs() -> Vec<(&'static CStr, i64)> {
        WATCHDOGS.lock().unwrap().clone()
    }
}
/// Total context switches are not tracked; true inside an interrupt handler.
pub fn in_isr() -> bool {
    false
}
