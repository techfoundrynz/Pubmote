use super::time;
use crate::FOREVER;
use alloc::collections::VecDeque;
use core::ops::{Deref, DerefMut};
use std::{
    sync::{self, Condvar},
    time::{Duration, Instant},
};

/// A FreeRTOS mutex with priority inheritance. Never use it in an interrupt.
pub struct Mutex<T>(sync::Mutex<T>);
pub struct MutexGuard<'a, T>(sync::MutexGuard<'a, T>);
impl<T> Mutex<T> {
    pub const fn new(value: T) -> Self {
        Mutex(sync::Mutex::new(value))
    }
    pub fn lock(&self) -> MutexGuard<'_, T> {
        MutexGuard(self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }
    pub fn try_lock(&self) -> Option<MutexGuard<'_, T>> {
        if fake::DENY.get() {
            return None;
        }
        match self.0.try_lock() {
            Ok(g) => Some(MutexGuard(g)),
            Err(sync::TryLockError::Poisoned(e)) => Some(MutexGuard(e.into_inner())),
            Err(sync::TryLockError::WouldBlock) => None,
        }
    }
    pub fn lock_for(&self, timeout_ms: u32) -> Option<MutexGuard<'_, T>> {
        if timeout_ms == FOREVER {
            return Some(self.lock());
        }
        let until = Instant::now() + Duration::from_millis(timeout_ms as u64);
        loop {
            if let Some(guard) = self.try_lock() {
                return Some(guard);
            }
            if Instant::now() >= until {
                return None;
            }
            std::thread::sleep(Duration::from_micros(200));
        }
    }
}
impl<T> Deref for MutexGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}
impl<T> DerefMut for MutexGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.0
    }
}

/// Data behind a spinlock with interrupts off (`portENTER_CRITICAL`). Keep the
/// closure short: no logging, allocation or blocking. Works in interrupts.
pub struct Critical<T>(sync::Mutex<T>);
impl<T> Critical<T> {
    pub const fn new(value: T) -> Self {
        Critical(sync::Mutex::new(value))
    }
    pub fn with<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        f(&mut self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }
}
impl<T: Copy> Critical<T> {
    pub fn get(&self) -> T {
        self.with(|v| *v)
    }
    pub fn set(&self, value: T) {
        self.with(|v| *v = value)
    }
}

/// Waits on `condvar` until `ready` yields a value. A timed wait on a manual
/// clock moves the clock and checks once more.
fn wait<S, R>(
    state: &sync::Mutex<S>,
    condvar: &Condvar,
    timeout_ms: u32,
    mut ready: impl FnMut(&mut S) -> Option<R>,
) -> Option<R> {
    let mut guard = state.lock().unwrap();
    if let Some(r) = ready(&mut guard) {
        return Some(r);
    }
    if timeout_ms == 0 {
        return None;
    }
    if timeout_ms != FOREVER && time::fake::is_manual() {
        drop(guard);
        time::fake::advance_ms(timeout_ms as u64);
        return ready(&mut state.lock().unwrap());
    }
    let until = (timeout_ms != FOREVER).then(|| Instant::now() + Duration::from_millis(timeout_ms as u64));
    loop {
        guard = match until {
            None => condvar.wait(guard).unwrap(),
            Some(u) => {
                let left = u.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return None;
                }
                condvar.wait_timeout(guard, left).unwrap().0
            }
        };
        if let Some(r) = ready(&mut guard) {
            return Some(r);
        }
    }
}

/// A FreeRTOS queue that owns its items.
pub struct Queue<T> {
    items: sync::Mutex<VecDeque<T>>,
    changed: Condvar,
    capacity: usize,
}
impl<T: Send> Queue<T> {
    /// `None` when out of memory.
    pub fn new(capacity: usize) -> Option<Self> {
        Some(Queue { items: Default::default(), changed: Condvar::new(), capacity })
    }
    /// Gives the item back when the queue stays full.
    pub fn send(&self, item: T, timeout_ms: u32) -> Result<(), T> {
        let mut item = Some(item);
        let sent = wait(&self.items, &self.changed, timeout_ms, |q| {
            (q.len() < self.capacity).then(|| q.push_back(item.take().unwrap()))
        });
        match sent {
            Some(()) => {
                self.changed.notify_all();
                Ok(())
            }
            None => Err(item.unwrap()),
        }
    }
    pub fn send_from_isr(&self, item: T) -> Result<(), T> {
        self.send(item, 0)
    }
    pub fn receive(&self, timeout_ms: u32) -> Option<T> {
        let item = wait(&self.items, &self.changed, timeout_ms, |q| q.pop_front());
        self.changed.notify_all();
        item
    }
    pub fn len(&self) -> usize {
        self.items.lock().unwrap().len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn spaces(&self) -> usize {
        self.capacity - self.len()
    }
    /// Drops all items.
    pub fn clear(&self) {
        self.items.lock().unwrap().clear();
        self.changed.notify_all();
    }
}

/// A binary semaphore, first empty.
pub struct Semaphore {
    given: sync::Mutex<bool>,
    changed: Condvar,
}
impl Semaphore {
    #[allow(clippy::new_without_default)]
    pub const fn new() -> Self {
        Semaphore { given: sync::Mutex::new(false), changed: Condvar::new() }
    }
    pub fn give(&self) {
        *self.given.lock().unwrap() = true;
        self.changed.notify_one();
    }
    pub fn give_from_isr(&self) {
        self.give();
    }
    /// True if the semaphore was taken in time.
    pub fn take(&self, timeout_ms: u32) -> bool {
        wait(&self.given, &self.changed, timeout_ms, |g| core::mem::take(g).then_some(())).is_some()
    }
}

pub mod fake {
    use core::cell::Cell;
    std::thread_local! { pub(super) static DENY: Cell<bool> = const { Cell::new(false) }; }
    /// On this thread, every lock attempt with a time limit fails.
    pub fn deny_timed_locks(deny: bool) {
        DENY.set(deny);
    }
}
