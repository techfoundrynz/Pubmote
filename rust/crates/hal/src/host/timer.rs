use super::time;
use crate::EspResult;
use alloc::{boxed::Box, sync::Arc, vec::Vec};
use std::sync::Mutex;

type Callback = Arc<dyn Fn() + Send + Sync>;
struct Entry {
    id: u64,
    callback: Callback,
    due: Option<i64>,
    period: Option<u64>,
    generation: u64,
}
static ENTRIES: Mutex<(u64, Vec<Entry>)> = Mutex::new((0, Vec::new()));

/// An `esp_timer`. Callbacks run on the timer task and must not block.
pub struct Timer(u64);

impl Timer {
    pub fn new(_name: &'static core::ffi::CStr, callback: impl Fn() + Send + Sync + 'static) -> EspResult<Timer> {
        let callback: Box<dyn Fn() + Send + Sync> = Box::new(callback);
        let mut all = ENTRIES.lock().unwrap();
        all.0 += 1;
        let id = all.0;
        all.1.push(Entry { id, callback: callback.into(), due: None, period: None, generation: 0 });
        Ok(Timer(id))
    }
    fn arm(&self, delay: Option<u64>, period: Option<u64>) {
        let now = time::now_us();
        let mut all = ENTRIES.lock().unwrap();
        let Some(entry) = all.1.iter_mut().find(|e| e.id == self.0) else { return };
        entry.due = delay.map(|d| now + d as i64);
        entry.period = period;
        entry.generation += 1;
        let (id, generation) = (entry.id, entry.generation);
        drop(all);
        if let Some(delay) = delay
            && !time::fake::is_manual()
        {
            std::thread::spawn(move || run_real(id, generation, delay));
        }
    }
    /// Starts or restarts the timer. (C code always stops before starting.)
    pub fn start_once(&self, us: u64) -> EspResult {
        self.arm(Some(us), None);
        Ok(())
    }
    pub fn start_periodic(&self, us: u64) -> EspResult {
        self.arm(Some(us), Some(us));
        Ok(())
    }
    pub fn stop(&self) {
        self.arm(None, None);
    }
    pub fn is_active(&self) -> bool {
        ENTRIES.lock().unwrap().1.iter().any(|e| e.id == self.0 && e.due.is_some())
    }
}
impl Drop for Timer {
    fn drop(&mut self) {
        ENTRIES.lock().unwrap().1.retain(|e| e.id != self.0);
    }
}

fn run_real(id: u64, generation: u64, delay: u64) {
    loop {
        std::thread::sleep(std::time::Duration::from_micros(delay));
        let mut all = ENTRIES.lock().unwrap();
        let Some(entry) = all.1.iter_mut().find(|e| e.id == id && e.generation == generation) else { return };
        let (callback, repeat) = (entry.callback.clone(), entry.period.is_some());
        if !repeat {
            entry.due = None;
        }
        drop(all);
        callback();
        if !repeat {
            return;
        }
    }
}

/// The earliest timer due at or before `end`, taken off the queue.
pub(super) fn next_due(end: i64) -> Option<(i64, Box<dyn FnOnce()>)> {
    let mut all = ENTRIES.lock().unwrap();
    let entry = all.1.iter_mut().filter(|e| e.due.is_some_and(|d| d <= end)).min_by_key(|e| e.due)?;
    let at = entry.due.unwrap();
    entry.due = entry.period.map(|p| at + p.max(1) as i64);
    let callback = entry.callback.clone();
    Some((at, Box::new(move || callback())))
}
pub(super) fn next_due_at() -> Option<i64> {
    ENTRIES.lock().unwrap().1.iter().filter_map(|e| e.due).min()
}
pub mod fake {
    pub fn reset() {
        super::ENTRIES.lock().unwrap().1.clear();
    }
}
