//! Locks and queues on the `esp-rtos` scheduler.
//!
//! All waitable objects share one spinlock ([`IPC`]). So the objects themselves hold no atomics,
//! and still work if an allocation that contains them ends up in PSRAM, where the ESP32-S3 has
//! no atomic instructions. The lock is only held for a few microseconds.
use super::task;
use crate::FOREVER;
use alloc::collections::VecDeque;
use core::{
    cell::UnsafeCell,
    ops::{Deref, DerefMut},
};
use esp_radio_rtos_driver as rtos;
use esp_sync::RawMutex;
use rtos::wait_queue::WaitQueueHandle;

pub(super) static IPC: RawMutex = RawMutex::new();

/// Absolute end of a wait, in scheduler time. `None` waits forever.
#[derive(Clone, Copy)]
pub(super) struct Deadline(Option<u64>);
impl Deadline {
    pub(super) fn after(timeout_ms: u32) -> Self {
        Deadline((timeout_ms != FOREVER).then(|| rtos::now() + timeout_ms as u64 * 1000))
    }
    fn passed(self) -> bool {
        self.0.is_some_and(|d| rtos::now() >= d)
    }
}

/// A list of blocked tasks, allocated on the first wait. Use it only with [`IPC`] held.
pub(super) struct Waiters(Option<WaitQueueHandle>);
impl Waiters {
    pub(super) const fn new() -> Self {
        Waiters(None)
    }
    /// Blocks the current task as soon as the caller releases [`IPC`].
    pub(super) fn wait(&mut self, deadline: Deadline) {
        self.0.get_or_insert_with(WaitQueueHandle::new).wait_until(deadline.0);
    }
    pub(super) fn wake_all(&self) {
        if let Some(queue) = &self.0 {
            queue.notify();
        }
    }
}

/// Runs `step` with [`IPC`] held until it yields a value or the time is over. `step` gets `true`
/// when it must put the task to sleep.
pub(super) fn block_on<R>(timeout_ms: u32, mut step: impl FnMut(Option<Deadline>) -> Option<R>) -> Option<R> {
    if timeout_ms == 0 {
        return IPC.lock(|| step(None));
    }
    let deadline = Deadline::after(timeout_ms);
    loop {
        let wait = (!deadline.passed()).then_some(deadline);
        let result = IPC.lock(|| step(wait));
        if result.is_some() || wait.is_none() {
            return result;
        }
    }
}

struct MutexState {
    locked: bool,
    owner: Option<task::Owner>,
    waiters: Waiters,
}
/// A FreeRTOS mutex with priority inheritance. Never use it in an interrupt.
pub struct Mutex<T> {
    state: UnsafeCell<MutexState>,
    value: UnsafeCell<T>,
}
// SAFETY: `state` is only used with `IPC` held, `value` only by the task that locked the mutex.
unsafe impl<T: Send> Sync for Mutex<T> {}
unsafe impl<T: Send> Send for Mutex<T> {}
pub struct MutexGuard<'a, T> {
    mutex: &'a Mutex<T>,
    // A guard must be released by the task that took it.
    not_send: core::marker::PhantomData<*const ()>,
}
// SAFETY: a shared guard only gives shared access to the value.
unsafe impl<T: Sync> Sync for MutexGuard<'_, T> {}
impl<T> Mutex<T> {
    pub const fn new(value: T) -> Self {
        Mutex {
            state: UnsafeCell::new(MutexState { locked: false, owner: None, waiters: Waiters::new() }),
            value: UnsafeCell::new(value),
        }
    }
    pub fn lock(&self) -> MutexGuard<'_, T> {
        self.lock_for(FOREVER).unwrap()
    }
    pub fn try_lock(&self) -> Option<MutexGuard<'_, T>> {
        self.lock_for(0)
    }
    pub fn lock_for(&self, timeout_ms: u32) -> Option<MutexGuard<'_, T>> {
        block_on(timeout_ms, |wait| {
            // SAFETY: `IPC` is held.
            let state = unsafe { &mut *self.state.get() };
            if !state.locked {
                state.locked = true;
                state.owner = task::Owner::current_takes();
                return Some(());
            }
            if let Some(deadline) = wait {
                if let Some(owner) = &state.owner {
                    owner.inherit_from_current();
                }
                state.waiters.wait(deadline);
            }
            None
        })?;
        Some(MutexGuard { mutex: self, not_send: core::marker::PhantomData })
    }
}
impl<T> Drop for MutexGuard<'_, T> {
    fn drop(&mut self) {
        IPC.lock(|| {
            // SAFETY: `IPC` is held.
            let state = unsafe { &mut *self.mutex.state.get() };
            state.locked = false;
            if let Some(owner) = state.owner.take() {
                owner.gives();
            }
            state.waiters.wake_all();
        });
    }
}
impl<T> Deref for MutexGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: this guard owns the lock.
        unsafe { &*self.mutex.value.get() }
    }
}
impl<T> DerefMut for MutexGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: this guard owns the lock.
        unsafe { &mut *self.mutex.value.get() }
    }
}

/// Data behind a spinlock with interrupts off (`portENTER_CRITICAL`). Keep the
/// closure short: no logging, allocation or blocking. Works in interrupts.
/// It holds an atomic, so it must live in a static or in internal RAM.
pub struct Critical<T> {
    lock: RawMutex,
    value: UnsafeCell<T>,
}
// SAFETY: `value` is only used with `lock` held.
unsafe impl<T: Send> Sync for Critical<T> {}
impl<T> Critical<T> {
    pub const fn new(value: T) -> Self {
        Critical { lock: RawMutex::new(), value: UnsafeCell::new(value) }
    }
    #[inline]
    pub fn with<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        // SAFETY: the lock is held and panics if it is taken twice by the same core.
        self.lock.lock_non_reentrant(|| f(unsafe { &mut *self.value.get() }))
    }
    /// The value without the lock, for the panic handler.
    ///
    /// # Safety
    /// No other context may use the value, or a mixed-up value must do no harm.
    #[allow(clippy::mut_from_ref)]
    pub(super) unsafe fn after_crash(&self) -> &mut T {
        // SAFETY: promised by the caller.
        unsafe { &mut *self.value.get() }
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

struct QueueState<T> {
    items: VecDeque<T>,
    changed: Waiters,
}
/// A FreeRTOS queue that owns its items.
pub struct Queue<T> {
    state: UnsafeCell<QueueState<T>>,
    capacity: usize,
}
// SAFETY: `state` is only used with `IPC` held.
unsafe impl<T: Send> Sync for Queue<T> {}
unsafe impl<T: Send> Send for Queue<T> {}
impl<T: Send> Queue<T> {
    /// `None` when out of memory.
    pub fn new(capacity: usize) -> Option<Self> {
        let mut items = VecDeque::new();
        items.try_reserve_exact(capacity).ok()?;
        Some(Queue { state: UnsafeCell::new(QueueState { items, changed: Waiters::new() }), capacity })
    }
    fn with<R>(&self, f: impl FnOnce(&mut QueueState<T>) -> R) -> R {
        // SAFETY: `IPC` is held.
        IPC.lock(|| f(unsafe { &mut *self.state.get() }))
    }
    /// Gives the item back when the queue stays full.
    pub fn send(&self, item: T, timeout_ms: u32) -> Result<(), T> {
        let mut item = Some(item);
        let sent = block_on(timeout_ms, |wait| {
            // SAFETY: `IPC` is held.
            let state = unsafe { &mut *self.state.get() };
            if state.items.len() < self.capacity {
                state.items.push_back(item.take()?);
                state.changed.wake_all();
                return Some(());
            }
            if let Some(deadline) = wait {
                state.changed.wait(deadline);
            }
            None
        });
        match (sent, item) {
            (None, Some(item)) => Err(item),
            _ => Ok(()),
        }
    }
    pub fn send_from_isr(&self, item: T) -> Result<(), T> {
        self.send(item, 0)
    }
    pub fn receive(&self, timeout_ms: u32) -> Option<T> {
        block_on(timeout_ms, |wait| {
            // SAFETY: `IPC` is held.
            let state = unsafe { &mut *self.state.get() };
            let item = state.items.pop_front();
            if item.is_some() {
                state.changed.wake_all();
            } else if let Some(deadline) = wait {
                state.changed.wait(deadline);
            }
            item
        })
    }
    pub fn len(&self) -> usize {
        self.with(|s| s.items.len())
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn spaces(&self) -> usize {
        self.capacity - self.len()
    }
    /// Drops all items.
    pub fn clear(&self) {
        // One by one, so that no item is dropped with interrupts off.
        while self.receive(0).is_some() {}
    }
}

struct SemaphoreState {
    given: bool,
    waiters: Waiters,
}
/// A binary semaphore, first empty.
pub struct Semaphore(UnsafeCell<SemaphoreState>);
// SAFETY: the state is only used with `IPC` held.
unsafe impl Sync for Semaphore {}
unsafe impl Send for Semaphore {}
impl Semaphore {
    #[allow(clippy::new_without_default)]
    pub const fn new() -> Self {
        Semaphore(UnsafeCell::new(SemaphoreState { given: false, waiters: Waiters::new() }))
    }
    #[esp_hal::ram]
    pub fn give(&self) {
        IPC.lock(|| {
            // SAFETY: `IPC` is held.
            let state = unsafe { &mut *self.0.get() };
            state.given = true;
            state.waiters.wake_all();
        });
    }
    #[esp_hal::ram]
    pub fn give_from_isr(&self) {
        self.give();
    }
    /// True if the semaphore was taken in time.
    pub fn take(&self, timeout_ms: u32) -> bool {
        block_on(timeout_ms, |wait| {
            // SAFETY: `IPC` is held.
            let state = unsafe { &mut *self.0.get() };
            if core::mem::take(&mut state.given) {
                return Some(());
            }
            if let Some(deadline) = wait {
                state.waiters.wait(deadline);
            }
            None
        })
        .is_some()
    }
}
