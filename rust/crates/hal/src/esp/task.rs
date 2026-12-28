//! Tasks on the `esp-rtos` scheduler, with the parts of FreeRTOS that the firmware uses:
//! notifications, stack high-water marks and priority inheritance.
use super::{
    heap,
    sync::{IPC, Waiters, block_on as wait_until_some},
    time,
};
use crate::{EspErr, EspResult, Pool};
use alloc::boxed::Box;
use core::{
    alloc::Layout,
    cell::UnsafeCell,
    ffi::CStr,
    future::Future,
    pin::pin,
    sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
    task::{Context, Poll, RawWaker, RawWakerVTable, Waker},
};
use esp_hal::{interrupt::RunLevel, system::Cpu};
use esp_radio_rtos_driver::{self as rtos, ThreadPtr};
use esp_rtos::thread::{JoinHandle, Stack, ThreadSpawner};

unsafe extern "Rust" {
    // Exported by `esp-rtos` for the radio driver, which keeps them private.
    fn esp_rtos_task_priority(task: ThreadPtr) -> u32;
    fn esp_rtos_set_task_priority(task: ThreadPtr, priority: u32);
}

/// The FreeRTOS port has a separate interrupt stack. Here interrupts use the stack of the running
/// task, so each task gets this much more than it asks for.
const ISR_STACK: u32 = 1024;
const PAINT: u8 = 0xA5;
/// Bytes at the low end that belong to the stack guard of `esp-rtos`.
const GUARD: usize = 64;
const SLOTS: usize = 40;

/// How to create a task. Stack sizes are in bytes.
#[derive(Clone, Copy)]
pub struct TaskConfig {
    pub name: &'static CStr,
    pub stack: u32,
    pub priority: u32,
    /// `None` lets the scheduler choose the core.
    pub core: Option<u32>,
}

/// Memory of a task that this module allocated.
#[derive(Clone, Copy)]
struct Block {
    base: *mut u8,
    /// Usable stack above the guard.
    stack: usize,
    layout: Layout,
}
struct Slot {
    used: bool,
    generation: u32,
    thread: Option<ThreadPtr>,
    name: &'static CStr,
    count: u32,
    notified: Waiters,
    block: Option<Block>,
    /// The block is a [`PsramStack`] and must not be freed.
    keep_block: bool,
    /// Set after the body returned.
    ended: bool,
    join: Option<JoinHandle<()>>,
    /// Own priority while a mutex raised it.
    inherited_over: Option<u32>,
    mutexes: u32,
}
impl Slot {
    const FREE: Slot = Slot {
        used: false,
        generation: 0,
        thread: None,
        name: c"",
        count: 0,
        notified: Waiters::new(),
        block: None,
        keep_block: false,
        ended: false,
        join: None,
        inherited_over: None,
        mutexes: 0,
    };
    fn claim(&mut self, name: &'static CStr) {
        // 24 bits, so that a handle fits into the data of a waker.
        let generation = self.generation.wrapping_add(1) & 0xff_ffff;
        // The wait queue is reused: the slot has no waiter now.
        let notified = core::mem::replace(&mut self.notified, Waiters::new());
        *self = Slot { used: true, generation, name, notified, ..Slot::FREE };
    }
}
struct Table(UnsafeCell<[Slot; SLOTS]>);
// SAFETY: only used through `with`, or by callers that hold `IPC`.
unsafe impl Sync for Table {}
static TABLE: Table = Table(UnsafeCell::new([const { Slot::FREE }; SLOTS]));

fn with<R>(f: impl FnOnce(&mut [Slot; SLOTS]) -> R) -> R {
    // SAFETY: `IPC` is held.
    IPC.lock(|| f(unsafe { &mut *TABLE.0.get() }))
}

/// The threads that ran when the watchdog fired, one for each core.
static RUNNING_NOW: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
/// Call on the core itself.
pub(super) fn note_running(core: usize) {
    if RUNNING.load(Relaxed) {
        RUNNING_NOW[core].store(rtos::current_task().as_ptr() as u32, Relaxed);
    }
}
pub(super) fn running_thread(core: usize) -> u32 {
    RUNNING_NOW[core].load(Relaxed)
}
/// Name of the thread from [`note_running`]. Takes no lock, for the panic handler.
pub(super) fn running_name(core: usize) -> &'static str {
    let thread = RUNNING_NOW[core].load(Relaxed);
    after_crash()
        .iter()
        .find(|s| s.used && s.thread.is_some_and(|t| t.as_ptr() as u32 == thread))
        .and_then(|s| s.name.to_str().ok())
        .unwrap_or("?")
}
/// The table without its lock, to read it after a crash.
fn after_crash() -> &'static [Slot; SLOTS] {
    // SAFETY: the caller only reads, and the other core is stopped or changes other slots.
    unsafe { &*TABLE.0.get() }
}
/// Calls `f` with the name, the saved registers and the end of the stack of each thread, for the core
/// dump. The end is 0 for a stack that this module did not make.
pub(super) fn each_after_crash(mut f: impl FnMut(&'static CStr, u32, u32)) {
    for slot in after_crash().iter().filter(|s| s.used) {
        let Some(thread) = slot.thread else { continue };
        let end = slot.block.map_or(0, |b| b.base as u32 + (GUARD + b.stack) as u32);
        f(slot.name, thread.as_ptr() as u32, end);
    }
}
/// Names the calling thread, if this module did not start it.
pub(super) fn set_name(name: &'static CStr) {
    current().with(|s| s.name = name);
}

/// True once the scheduler runs. Before that there is only one context, and no current task.
static RUNNING: AtomicBool = AtomicBool::new(false);
pub(super) fn set_running() {
    RUNNING.store(true, Relaxed);
}

/// A task. Copies refer to the same task. Using it after the task ended does nothing.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TaskHandle {
    slot: u8,
    generation: u32,
}
impl TaskHandle {
    fn with<R>(self, f: impl FnOnce(&mut Slot) -> R) -> Option<R> {
        with(|slots| slots[self.slot as usize].alive(self).map(f))
    }
    /// The handle as a number, for wakers. The upper bits of the generation are lost: a clash needs a
    /// waker that outlives 16 million tasks in the same slot.
    pub(super) fn to_raw(self) -> u32 {
        self.generation << 8 | self.slot as u32
    }
    pub(super) fn from_raw(raw: u32) -> Self {
        TaskHandle { slot: raw as u8, generation: raw >> 8 }
    }
    pub fn notify(&self) {
        self.with(|s| {
            s.count += 1;
            s.notified.wake_all();
        });
    }
    pub fn notify_from_isr(&self) {
        self.notify();
    }
    /// Lowest free stack so far, in bytes. Includes the part reserved for interrupts.
    pub fn stack_high_water(&self) -> u32 {
        let Some(Some(block)) = self.with(|s| s.block) else { return 0 };
        // SAFETY: the block belongs to a task that has not been cleaned up. The caller asks for a
        // running task, normally itself.
        let stack = unsafe { core::slice::from_raw_parts(block.base.add(GUARD), block.stack) };
        stack.iter().take_while(|b| **b == PAINT).count() as u32
    }
    pub fn name(&self) -> &'static CStr {
        self.with(|s| s.name).unwrap_or(c"")
    }
}
/// A running thread by its name (`xTaskGetHandle`).
pub fn find(name: &CStr) -> Option<TaskHandle> {
    with(|slots| {
        let index = slots.iter().position(|s| s.used && !s.ended && s.name == name)?;
        Some(TaskHandle { slot: index as u8, generation: slots[index].generation })
    })
}
impl Slot {
    fn alive(&mut self, handle: TaskHandle) -> Option<&mut Slot> {
        (self.used && self.generation == handle.generation).then_some(self)
    }
}

/// The task that holds a mutex.
pub(super) struct Owner(TaskHandle);
impl Owner {
    /// Call with `IPC` held. `None` before the scheduler runs.
    pub(super) fn current_takes() -> Option<Owner> {
        if !RUNNING.load(Relaxed) {
            return None;
        }
        let owner = current();
        owner.with(|s| s.mutexes += 1);
        Some(Owner(owner))
    }
    /// Raises the owner to the priority of the current task, which is about to wait for it.
    pub(super) fn inherit_from_current(&self) {
        self.0.with(|s| {
            let Some(thread) = s.thread else { return };
            // SAFETY: the threads are alive: one is current, the other holds a mutex.
            unsafe {
                let wanted = esp_rtos_task_priority(rtos::current_task());
                let own = esp_rtos_task_priority(thread);
                if wanted > own {
                    s.inherited_over.get_or_insert(own);
                    esp_rtos_set_task_priority(thread, wanted);
                }
            }
        });
    }
    /// The mutex is released. As in FreeRTOS, the priority drops with the last mutex.
    pub(super) fn gives(&self) {
        self.0.with(|s| {
            s.mutexes -= 1;
            if s.mutexes == 0
                && let (Some(own), Some(thread)) = (s.inherited_over.take(), s.thread)
            {
                // SAFETY: the thread is alive, it is releasing a mutex.
                unsafe { esp_rtos_set_task_priority(thread, own) };
                rtos::yield_task();
            }
        });
    }
}

macro_rules! stacks {
    ($base:expr, $kib:expr, $($size:literal)*) => {
        match $kib {
            // SAFETY: the block has the size and alignment of this type and no other user.
            $($size => ThreadSpawner::from_static(unsafe { &mut *$base.cast::<Stack<{ $size * 1024 }>>() }),)*
            _ => unreachable!(),
        }
    };
}
const MAX_KIB: u32 = 40;
fn stack_kib(config: &TaskConfig) -> u32 {
    (config.stack + ISR_STACK).div_ceil(1024).max(2)
}
fn allocate_block(kib: u32, pool: Pool) -> Option<Block> {
    let stack = kib as usize * 1024;
    // Guard and bookkeeping have the same size for every stack.
    let layout = Layout::from_size_align(size_of::<Stack<1024>>() - 1024 + stack, 16).unwrap();
    let base = heap::allocate(layout, pool);
    (!base.is_null()).then_some(Block { base, stack, layout })
}
/// Starts `body` on `block`.
fn start(config: TaskConfig, block: Block, keep_block: bool, body: Box<dyn FnOnce() + Send>) -> EspResult<TaskHandle> {
    // The bytes of the guard and the bookkeeping are overwritten below.
    // SAFETY: the block is ours and no thread runs on it.
    unsafe { block.base.write_bytes(PAINT, block.layout.size()) };
    let handle = with(|slots| {
        let index = slots.iter().position(|s| !s.used)?;
        slots[index].claim(config.name);
        slots[index].block = Some(block);
        slots[index].keep_block = keep_block;
        Some(TaskHandle { slot: index as u8, generation: slots[index].generation })
    })
    .ok_or(EspErr::NO_MEM)?;
    let kib = (block.stack / 1024) as u32;
    let mut spawner = stacks!(block.base, kib, 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25
        26 27 28 29 30 31 32 33 34 35 36 37 38 39 40)
    .with_priority(config.priority as usize);
    if let Ok(name) = config.name.to_str() {
        spawner = spawner.with_name(name);
    }
    match config.core {
        Some(0) => spawner = spawner.with_pinned_to(Cpu::ProCpu),
        Some(_) => spawner = spawner.with_pinned_to(Cpu::AppCpu),
        None => {}
    }
    let join = spawner.spawn(move || {
        let own = rtos::current_task();
        with(|slots| {
            // A finished foreign thread may have had the same address.
            for s in slots.iter_mut().filter(|s| s.thread == Some(own) && s.block.is_none()) {
                s.used = false;
                s.thread = None;
            }
            slots[handle.slot as usize].thread = Some(own);
        });
        body();
        handle.with(|s| s.ended = true);
    });
    handle.with(|s| s.join = Some(join));
    Ok(handle)
}
/// Runs `body` on a new task with an internal-RAM stack. The task ends when
/// `body` returns.
pub fn spawn(config: TaskConfig, body: impl FnOnce() + Send + 'static) -> EspResult<TaskHandle> {
    reap();
    let kib = stack_kib(&config);
    if kib > MAX_KIB {
        return Err(EspErr::INVALID_SIZE);
    }
    let block = allocate_block(kib, Pool::Internal).ok_or(EspErr::NO_MEM)?;
    start(config, block, false, Box::new(body)).inspect_err(|_| {
        // SAFETY: no thread was started on the block.
        unsafe { heap::release(block.base, block.layout) }
    })
}

/// Frees the memory of ended tasks. FreeRTOS does this in the idle task.
pub(super) fn reap() {
    loop {
        let ended = with(|slots| {
            slots
                .iter_mut()
                .find(|s| s.used && s.ended && s.join.is_some())
                .map(|s| (s.join.take().unwrap(), s.block.unwrap(), s.keep_block, s.generation, s as *mut Slot))
        });
        let Some((join, block, keep, generation, slot)) = ended else { return };
        // Waits for the last instructions of the thread. The spawner does not own the block.
        core::mem::forget(join.join());
        if !keep {
            // SAFETY: the thread is gone and `start` got the block from `allocate_block`.
            unsafe { heap::release(block.base, block.layout) };
        }
        IPC.lock(|| {
            // SAFETY: `slot` points into `TABLE` and `IPC` is held.
            let slot = unsafe { &mut *slot };
            if slot.generation == generation {
                slot.used = false;
                slot.thread = None;
            }
        });
    }
}

struct PsramState {
    block: Option<Block>,
    task: Option<TaskHandle>,
}
/// A stack in PSRAM that is allocated once and reused, for tasks that never
/// write flash or enter deep sleep. Falls back to an internal stack.
pub struct PsramStack(UnsafeCell<PsramState>);
// SAFETY: the state is only used with `IPC` held.
unsafe impl Sync for PsramStack {}
impl PsramStack {
    #[allow(clippy::new_without_default)]
    pub const fn new() -> Self {
        PsramStack(UnsafeCell::new(PsramState { block: None, task: None }))
    }
    fn state<R>(&self, f: impl FnOnce(&mut PsramState) -> R) -> R {
        // SAFETY: `IPC` is held.
        IPC.lock(|| f(unsafe { &mut *self.0.get() }))
    }
    /// The previous task on this stack must have ended.
    pub fn spawn(&'static self, config: TaskConfig, body: impl FnOnce() + Send + 'static) -> EspResult<TaskHandle> {
        // The previous task may have signalled its end just before it returns.
        let wait_until = time::now_ms() + 100;
        loop {
            reap();
            match self.state(|s| s.task) {
                Some(task) if task.with(|_| ()).is_some() => {
                    if time::now_ms() > wait_until {
                        return Err(EspErr::INVALID_STATE);
                    }
                    delay_ms(1);
                }
                _ => break,
            }
        }
        let kib = stack_kib(&config);
        if kib > MAX_KIB {
            return Err(EspErr::INVALID_SIZE);
        }
        let block = match self.state(|s| s.block) {
            Some(block) if block.stack >= kib as usize * 1024 => block,
            _ => {
                let Some(block) = allocate_block(kib, Pool::Psram) else { return spawn(config, body) };
                self.state(|s| s.block = Some(block));
                block
            }
        };
        let task = start(config, block, true, Box::new(body))?;
        self.state(|s| s.task = Some(task));
        Ok(task)
    }
}

/// The calling task. Threads of the radio driver get a handle on first use.
pub fn current() -> TaskHandle {
    let own = rtos::current_task();
    with(|slots| {
        let index = slots.iter().position(|s| s.used && s.thread == Some(own)).unwrap_or_else(|| {
            let index = slots.iter().position(|s| !s.used).expect("too many tasks");
            slots[index].claim(c"");
            slots[index].thread = Some(own);
            index
        });
        TaskHandle { slot: index as u8, generation: slots[index].generation }
    })
}
/// A running task by its name (`xTaskGetHandle`).
pub fn find(name: &CStr) -> Option<TaskHandle> {
    with(|slots| {
        let index = slots.iter().position(|s| s.used && !s.ended && s.name == name)?;
        Some(TaskHandle { slot: index as u8, generation: slots[index].generation })
    })
}
/// `ulTaskNotifyTake(pdTRUE, ..)`: waits for a notification of this task, clears
/// the count and returns it (0 on timeout).
pub fn notify_take(timeout_ms: u32) -> u32 {
    let own = current();
    wait_until_some(timeout_ms, |wait| {
        own.with(|s| {
            let count = core::mem::take(&mut s.count);
            if count == 0
                && let Some(deadline) = wait
            {
                s.notified.wait(deadline);
            }
            (count != 0).then_some(count)
        })?
    })
    .unwrap_or(0)
}
/// Runs a future on this thread, which sleeps while the future waits. For early boot and for long jobs on
/// their own thread, never for code that runs on an executor. Uses up the notifications of the thread.
pub fn block_on<F: Future>(future: F) -> F::Output {
    // The waker data is the task handle itself, so a late wake-up of an ended task does nothing.
    static WAKER: RawWakerVTable = RawWakerVTable::new(|data| RawWaker::new(data, &WAKER), wake, wake, |_| {});
    fn wake(data: *const ()) {
        let data = data.addr() as u32;
        TaskHandle { slot: data as u8, generation: data >> 8 }.notify();
    }
    let own = current();
    let data = core::ptr::without_provenance(((own.generation << 8) | own.slot as u32) as usize);
    // SAFETY: the functions of the table accept any data.
    let waker = unsafe { Waker::from_raw(RawWaker::new(data, &WAKER)) };
    let mut context = Context::from_waker(&waker);
    let mut future = pin!(future);
    loop {
        if let Poll::Ready(result) = future.as_mut().poll(&mut context) {
            return result;
        }
        notify_take(crate::FOREVER);
    }
}
/// `vTaskDelay(pdMS_TO_TICKS(ms))`.
pub fn delay_ms(ms: u32) {
    if !RUNNING.load(Relaxed) {
        time::delay_us(ms * 1000);
    } else if ms == 0 {
        rtos::yield_task();
    } else {
        rtos::usleep_until(rtos::now() + ms as u64 * 1000);
    }
}
/// Fixed-rate loop helper (`xTaskDelayUntil`).
pub struct Interval {
    next: u64,
    period_ms: u32,
}
impl Interval {
    pub fn new(period_ms: u32) -> Self {
        Interval { next: rtos::now(), period_ms }
    }
    /// Waits for the next period. Returns false if it had already passed.
    pub fn wait(&mut self) -> bool {
        self.next += self.period_ms as u64 * 1000;
        let early = self.next > rtos::now();
        if early {
            rtos::usleep_until(self.next);
        }
        early
    }
}
pub use super::wdt::Wdt;
/// Total context switches are not tracked; true inside an interrupt handler.
pub fn in_isr() -> bool {
    !RunLevel::current().is_thread()
}
