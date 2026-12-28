//! The four embassy executors, each on its own `esp-rtos` thread. See `docs/ARCHITECTURE.md`.
use super::{
    heap,
    sync::Critical,
    task::{self, TaskConfig},
};
use crate::{EspErr, EspResult, Exec, MAX_STARTING, Pool, jobs};
use alloc::boxed::Box;
use core::{
    alloc::Layout,
    pin::pin,
    sync::atomic::{AtomicBool, Ordering::SeqCst},
    task::{Context, Poll, RawWaker, RawWakerVTable, Waker},
};
use embassy_executor::{SendSpawner, Spawner, raw::TaskStorage};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel, once_lock::OnceLock};
use embassy_time::{Duration, with_timeout};
use esp_radio_rtos_driver::{self as rtos, wait_queue::WaitQueueHandle};
use esp_rtos::embassy::Executor;

static SPAWNERS: Critical<[Option<SendSpawner>; Exec::COUNT]> = Critical::new([None; Exec::COUNT]);

/// Moves `value` to internal RAM for good. Executors and tasks hold atomics, which PSRAM does not support.
fn leak_internal<T>(value: T) -> EspResult<&'static mut T> {
    const { assert!(size_of::<T>() > 0) };
    let place = heap::allocate(Layout::new::<T>(), Pool::Internal).cast::<T>();
    if place.is_null() {
        return Err(EspErr::NO_MEM);
    }
    // SAFETY: the block has the layout of `T` and is never freed.
    unsafe {
        place.write(value);
        Ok(&mut *place)
    }
}

/// Spawns on the executor it was made for. Its futures need not be `Send`.
#[derive(Clone, Copy)]
pub struct LocalSpawner(Spawner);
impl LocalSpawner {
    /// The memory of the task is never freed: spawn permanent tasks only.
    pub fn spawn(&self, future: impl Future<Output = ()> + 'static) -> EspResult {
        let storage: &'static _ = leak_internal(TaskStorage::new())?;
        self.0.spawn(storage.spawn(|| future).map_err(|_| EspErr::INVALID_STATE)?);
        Ok(())
    }
}

/// Starts an executor. `init` runs on it first and can spawn futures that are not `Send`.
pub fn start(exec: Exec, init: impl FnOnce(LocalSpawner) + Send + 'static) -> EspResult {
    let config =
        TaskConfig { name: exec.name(), stack: exec.stack(), priority: exec.priority(), core: Some(exec.core()) };
    task::spawn(config, move || {
        // Made here because it must not move to another thread.
        let executor = leak_internal(Executor::new()).expect("no memory for an executor");
        executor.run(|spawner| {
            let local = LocalSpawner(spawner);
            if exec == Exec::Worker {
                local.spawn(jobs::run_queue()).unwrap();
            }
            local.spawn(attend(exec, local)).unwrap();
            init(local);
            SPAWNERS.with(|all| all[exec as usize] = Some(spawner.make_send()));
        })
    })?;
    Ok(())
}
type Starter = Box<dyn FnOnce(LocalSpawner) + Send>;
/// Tasks that must start on their own executor.
static STARTERS: [Channel<CriticalSectionRawMutex, Starter, MAX_STARTING>; Exec::COUNT] =
    [const { Channel::new() }; Exec::COUNT];

static WATCHDOGS: Critical<[Option<task::Wdt>; Exec::COUNT]> = Critical::new([const { None }; Exec::COUNT]);

/// Runs on each executor. Starts tasks, and restarts the remote if one keeps the executor busy for 5 s.
async fn attend(exec: Exec, spawner: LocalSpawner) {
    let watchdog = task::Wdt::new(exec.name());
    WATCHDOGS.with(|all| all[exec as usize] = Some(watchdog));
    loop {
        WATCHDOGS.with(|all| {
            if let Some(watchdog) = &all[exec as usize] {
                watchdog.feed();
            }
        });
        if let Ok(start) = with_timeout(Duration::from_secs(1), STARTERS[exec as usize].receive()).await {
            start(spawner);
        }
    }
}
/// Spawns a permanent task whose future is not `Send`. `make` runs on the executor soon. Fails if [`MAX_STARTING`]
/// others wait for that.
pub fn spawn_local<F: Future<Output = ()> + 'static>(
    exec: Exec,
    make: impl FnOnce() -> F + Send + 'static,
) -> EspResult {
    SPAWNERS.get()[exec as usize].ok_or(EspErr::INVALID_STATE)?;
    let start = Box::new(move |spawner: LocalSpawner| spawner.spawn(make()).expect("no memory for a task"));
    STARTERS[exec as usize].try_send(start).map_err(|_| EspErr::NO_MEM)
}
/// Spawns a permanent task on an executor that runs. The memory of the task is never freed.
pub fn spawn(exec: Exec, future: impl Future<Output = ()> + Send + 'static) -> EspResult {
    let spawner = SPAWNERS.get()[exec as usize].ok_or(EspErr::INVALID_STATE)?;
    let storage: &'static _ = leak_internal(TaskStorage::new())?;
    spawner.spawn(storage.spawn(|| future).map_err(|_| EspErr::INVALID_STATE)?);
    Ok(())
}
/// Runs `f`, which may block, on `Worker`. Jobs run one after the other. A dropped future does not stop its job.
pub async fn on_worker<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> R {
    jobs::queue(f).await
}
/// For a call on `Worker` that waits for up to 5 s and gives the CPU away meanwhile, such as the stop of the Wi-Fi
/// driver. The watchdog of the idle context still runs, as in the C++ firmware, which watches no worker.
pub(super) fn without_watchdog<R>(f: impl FnOnce() -> R) -> R {
    let watchdog = WATCHDOGS.with(|all| all[Exec::Worker as usize].take());
    let watched = watchdog.is_some();
    drop(watchdog);
    let result = f();
    if watched {
        let watchdog = task::Wdt::new(Exec::Worker.name());
        WATCHDOGS.with(|all| all[Exec::Worker as usize] = Some(watchdog));
    }
    result
}
/// Below `Worker`: these jobs calculate for seconds, and saves and the watchdog of `Worker` go first. They must
/// still sleep now and then for the idle context.
const BLOCKING_PRIORITY: u32 = 1;
/// Runs `f`, which may block, on a thread of its own with `stack` bytes of internal RAM.
pub async fn run_blocking<R: Send + 'static>(
    name: &'static core::ffi::CStr,
    stack: u32,
    f: impl FnOnce() -> R + Send + 'static,
) -> EspResult<R> {
    let (job, result) = jobs::pack(f);
    task::spawn(TaskConfig { name, stack, priority: BLOCKING_PRIORITY, core: Some(0) }, job)?;
    Ok(result.await)
}
/// [`run_blocking`] with a stack in PSRAM, for jobs that never touch the flash.
pub async fn run_blocking_on<R: Send + 'static>(
    stack: &'static task::PsramStack,
    name: &'static core::ffi::CStr,
    bytes: u32,
    f: impl FnOnce() -> R + Send + 'static,
) -> EspResult<R> {
    let (job, result) = jobs::pack(f);
    stack.spawn(TaskConfig { name, stack: bytes, priority: BLOCKING_PRIORITY, core: Some(0) }, job)?;
    Ok(result.await)
}

/// Wakes one blocked thread. Wakers point here, and the timer queue may keep one for longer than the thread lives.
/// So these are never freed, and a thread must accept the late wake of an earlier one.
struct Blocked {
    ready: AtomicBool,
    /// Made once, by the first thread that blocks here.
    queue: OnceLock<WaitQueueHandle>,
}
// SAFETY: the scheduler locks itself in each call of the queue.
unsafe impl Sync for Blocked {}
static BLOCKED: [Blocked; task::SLOTS] =
    [const { Blocked { ready: AtomicBool::new(false), queue: OnceLock::new() } }; task::SLOTS];
/// How long a wake can be late if it comes from the other core between the test and the wait of [`block_on`].
const LATE_WAKE_US: u64 = 5000;

const WAKER: RawWakerVTable = RawWakerVTable::new(|raw| RawWaker::new(raw, &WAKER), wake, wake, |_| ());
/// Timers call this with the lock of the scheduler held. It must take no lock that is ever held around a call of
/// the scheduler, such as the one in `sync`, or both cores can wait for each other.
fn wake(raw: *const ()) {
    // SAFETY: `block_on` made the pointer from a static.
    let blocked = unsafe { &*raw.cast::<Blocked>() };
    blocked.ready.store(true, SeqCst);
    if let Some(queue) = blocked.queue.try_get() {
        queue.notify();
    }
}
/// Runs a future on the calling thread. Only for early boot and inside [`run_blocking`], never on an executor.
pub fn block_on<R>(future: impl Future<Output = R>) -> R {
    let blocked = &BLOCKED[task::current().slot()];
    let queue = blocked.queue.get_or_init(WaitQueueHandle::new);
    // SAFETY: the table treats the data as a reference to a static, which it is.
    let waker = unsafe { Waker::new((&raw const *blocked).cast(), &WAKER) };
    let mut future = pin!(future);
    loop {
        blocked.ready.store(false, SeqCst);
        if let Poll::Ready(result) = future.as_mut().poll(&mut Context::from_waker(&waker)) {
            return result;
        }
        while !blocked.ready.load(SeqCst) {
            queue.wait_until(Some(rtos::now() + LATE_WAKE_US));
        }
    }
}
