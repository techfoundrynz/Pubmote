//! Blocking jobs whose result an async task waits for. Shared by both backends.
use alloc::boxed::Box;
use core::{cell::Cell, ptr::NonNull};
use embassy_sync::{
    blocking_mutex::{Mutex, raw::CriticalSectionRawMutex},
    channel::Channel,
    signal::Signal,
};

struct Slot<T> {
    result: Signal<CriticalSectionRawMutex, T>,
    /// Halves alive. A plain counter: atomics do not work in PSRAM, so `Arc` cannot be used.
    halves: Mutex<CriticalSectionRawMutex, Cell<u8>>,
}
/// One of the two ends of a result. The last one frees the slot.
struct Half<T>(NonNull<Slot<T>>);
// SAFETY: the slot is only used through its two locked fields.
unsafe impl<T: Send> Send for Half<T> {}
impl<T> Half<T> {
    fn pair() -> (Self, Self) {
        let slot = Box::new(Slot { result: Signal::new(), halves: Mutex::new(Cell::new(2)) });
        let slot = NonNull::from(Box::leak(slot));
        (Half(slot), Half(slot))
    }
    fn slot(&self) -> &Slot<T> {
        // SAFETY: the slot lives until the last half is dropped.
        unsafe { self.0.as_ref() }
    }
}
impl<T> Drop for Half<T> {
    fn drop(&mut self) {
        let left = self.slot().halves.lock(|halves| {
            halves.set(halves.get() - 1);
            halves.get()
        });
        if left == 0 {
            // SAFETY: this was the last half, and the slot comes from `Box::leak`.
            drop(unsafe { Box::from_raw(self.0.as_ptr()) });
        }
    }
}

pub(crate) type Job = Box<dyn FnOnce() + Send>;
static QUEUE: Channel<CriticalSectionRawMutex, Job, 8> = Channel::new();

/// Packs `f` as a job, and gives a future for its result. Dropping the future does not stop the job.
pub(crate) fn pack<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> (Job, impl Future<Output = R>) {
    let (sender, receiver) = Half::pair();
    let job = Box::new(move || sender.slot().result.signal(f()));
    (job, async move { receiver.slot().result.wait().await })
}
/// Queues `f` for the `Worker` executor.
pub(crate) async fn queue<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> R {
    let (job, result) = pack(f);
    QUEUE.send(job).await;
    result.await
}
/// The task on `Worker` that runs the queue, in order.
pub(crate) async fn run_queue() {
    loop {
        let job = QUEUE.receive().await;
        job();
        // Without this, a full queue would keep the executor from feeding its watchdog.
        embassy_futures::yield_now().await;
    }
}
