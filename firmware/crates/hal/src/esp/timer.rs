//! Timers with callbacks, which all run on one task (priority 22, core 0).
use super::{
    sync::{IPC, Waiters, block_on},
    task::{self, TaskConfig},
    time,
};
use crate::{EspErr, EspResult, FOREVER};
use alloc::{boxed::Box, vec::Vec};
use core::cell::UnsafeCell;

type Callback = Box<dyn Fn() + Send + Sync>;
struct Entry {
    id: u32,
    /// Taken out while it runs.
    callback: Option<Callback>,
    due: Option<i64>,
    period: Option<u64>,
}
struct State {
    next_id: u32,
    entries: Vec<Entry>,
    changed: bool,
    waiters: Waiters,
}
struct Shared(UnsafeCell<State>);
// SAFETY: only used through `with`, which holds `IPC`.
unsafe impl Sync for Shared {}
static STATE: Shared =
    Shared(UnsafeCell::new(State { next_id: 1, entries: Vec::new(), changed: false, waiters: Waiters::new() }));

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    // SAFETY: `IPC` is held.
    IPC.lock(|| f(unsafe { &mut *STATE.0.get() }))
}

/// Callbacks run on the timer task and must not block.
pub struct Timer(u32);

impl Timer {
    pub fn new(_name: &'static core::ffi::CStr, callback: impl Fn() + Send + Sync + 'static) -> EspResult<Timer> {
        let callback: Callback = Box::new(callback);
        with(|s| {
            s.entries.try_reserve(1).map_err(|_| EspErr::NO_MEM)?;
            let id = s.next_id;
            s.next_id += 1;
            s.entries.push(Entry { id, callback: Some(callback), due: None, period: None });
            Ok(Timer(id))
        })
    }
    fn arm(&self, delay: Option<u64>, period: Option<u64>) {
        let now = time::now_us();
        with(|s| {
            let Some(entry) = s.entries.iter_mut().find(|e| e.id == self.0) else { return };
            entry.due = delay.map(|d| now + d as i64);
            entry.period = period;
            if delay.is_some() {
                s.changed = true;
                s.waiters.wake_all();
            }
        });
    }
    /// Starts or restarts the timer.
    pub fn start_once(&self, us: u64) -> EspResult {
        self.arm(Some(us), None);
        Ok(())
    }
    pub fn start_periodic(&self, us: u64) -> EspResult {
        self.arm(Some(us), Some(us.max(1)));
        Ok(())
    }
    /// Runs the callback at once and then with this period.
    pub(super) fn start_now(&self, period_us: u64) {
        self.arm(Some(0), Some(period_us));
    }
    pub fn stop(&self) {
        self.arm(None, None);
    }
    pub fn is_active(&self) -> bool {
        with(|s| s.entries.iter().any(|e| e.id == self.0 && e.due.is_some()))
    }
}
impl Drop for Timer {
    fn drop(&mut self) {
        // The callback is dropped after the lock is released.
        let _entry = with(|s| {
            let index = s.entries.iter().position(|e| e.id == self.0)?;
            Some(s.entries.swap_remove(index))
        });
    }
}

enum Next {
    Run(u32, Callback),
    Sleep(u32),
}
fn next() -> Next {
    let now = time::now_us();
    with(|s| {
        s.changed = false;
        let first = s.entries.iter_mut().filter(|e| e.callback.is_some() && e.due.is_some()).min_by_key(|e| e.due);
        let Some(entry) = first else { return Next::Sleep(FOREVER) };
        let due = entry.due.unwrap();
        if due > now {
            // Whole milliseconds; the last one is waited for below.
            return Next::Sleep(((due - now) / 1000).min(3_600_000) as u32);
        }
        entry.due = entry.period.map(|p| due + p as i64);
        Next::Run(entry.id, entry.callback.take().unwrap())
    })
}
fn run() {
    loop {
        match next() {
            Next::Run(id, callback) => {
                callback();
                // Gives the callback back unless the timer was deleted meanwhile.
                let _rest = with(|s| match s.entries.iter_mut().find(|e| e.id == id) {
                    Some(entry) => entry.callback.replace(callback),
                    None => Some(callback),
                });
            }
            Next::Sleep(0) => esp_radio_rtos_driver::usleep(200),
            Next::Sleep(ms) => {
                block_on(ms, |wait| {
                    // SAFETY: `block_on` holds `IPC`.
                    let state = unsafe { &mut *STATE.0.get() };
                    if state.changed {
                        return Some(());
                    }
                    if let Some(deadline) = wait {
                        state.waiters.wait(deadline);
                    }
                    None
                });
            }
        }
    }
}
/// Starts the timer task.
pub(super) fn start() {
    task::spawn(TaskConfig { name: c"esp_timer", stack: 3584, priority: 22, core: Some(0) }, run).unwrap();
}
