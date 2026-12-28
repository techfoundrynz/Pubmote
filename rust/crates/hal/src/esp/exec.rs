//! The four embassy executors, each on its own `esp-rtos` thread. See `docs/ARCHITECTURE.md`.
use super::{
    heap,
    sync::Critical,
    task::{self, TaskConfig, TaskHandle},
};
use crate::{EspErr, EspResult, Exec, FOREVER, Pool, jobs};
use alloc::boxed::Box;
use core::{
    alloc::Layout,
    pin::pin,
    task::{Context, Poll, RawWaker, RawWakerVTable, Waker},
};
use embassy_executor::{SendSpawner, Spawner, raw::TaskStorage};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel};
use embassy_time::{Duration, with_timeout};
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
static STARTERS: [Channel<CriticalSectionRawMutex, Starter, 8>; Exec::COUNT] = [const { Channel::new() }; Exec::COUNT];

/// Runs on each executor. Starts tasks, and restarts the remote if one keeps the executor busy for 5 s.
async fn attend(exec: Exec, spawner: LocalSpawner) {
    let watchdog = task::Wdt::new(exec.name());
    loop {
        watchdog.feed();
        if let Ok(start) = with_timeout(Duration::from_secs(1), STARTERS[exec as usize].receive()).await {
            start(spawner);
        }
    }
}
/// Spawns a permanent task whose future is not `Send`. `make` runs on the executor soon.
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
/// Runs `f`, which may block, on a thread of its own with `stack` bytes of internal RAM.
pub async fn run_blocking<R: Send + 'static>(
    name: &'static core::ffi::CStr,
    stack: u32,
    f: impl FnOnce() -> R + Send + 'static,
) -> EspResult<R> {
    let (job, result) = jobs::pack(f);
    task::spawn(TaskConfig { name, stack, priority: 3, core: Some(0) }, job)?;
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
    stack.spawn(TaskConfig { name, stack: bytes, priority: 3, core: Some(0) }, job)?;
    Ok(result.await)
}

/// A waker that notifies a thread. The handle fits in the data pointer, so nothing has to be freed.
const WAKER: RawWakerVTable = RawWakerVTable::new(|raw| RawWaker::new(raw, &WAKER), notify, notify, |_| ());
fn notify(raw: *const ()) {
    TaskHandle::from_raw(raw.addr() as u32).notify()
}
/// Runs a future on the calling thread. Only for early boot and inside [`run_blocking`], never on an executor.
pub fn block_on<R>(future: impl Future<Output = R>) -> R {
    let raw = core::ptr::without_provenance(task::current().to_raw() as usize);
    // SAFETY: the table only uses the data as a number.
    let waker = unsafe { Waker::new(raw, &WAKER) };
    let mut future = pin!(future);
    loop {
        if let Poll::Ready(result) = future.as_mut().poll(&mut Context::from_waker(&waker)) {
            return result;
        }
        task::notify_take(FOREVER);
    }
}
