//! The executors on the host. With the manual clock (tests) all tasks run on the calling thread, driven by
//! [`fake`]. With the real clock (simulator) each executor has a thread.
use super::time;
use crate::{EspErr, EspResult, Exec, MAX_STARTING, jobs};
use std::{
    boxed::Box,
    cell::{Cell, RefCell},
    pin::{Pin, pin},
    rc::Rc,
    sync::{Arc, Condvar, Mutex},
    task::{Context, Poll, Wake, Waker},
    vec::Vec,
};

/// Wakes the thread of a pool.
#[derive(Default)]
struct Bell {
    rung: Mutex<bool>,
    changed: Condvar,
}
impl Bell {
    fn ring(&self) {
        *self.rung.lock().unwrap() = true;
        self.changed.notify_all();
    }
    fn wait(&self) {
        let mut rung = self.rung.lock().unwrap();
        while !*rung {
            rung = self.changed.wait(rung).unwrap();
        }
        *rung = false;
    }
}
struct Flag {
    ready: Mutex<bool>,
    bell: Arc<Bell>,
}
impl Flag {
    fn new(bell: &Arc<Bell>) -> Arc<Self> {
        Arc::new(Flag { ready: Mutex::new(true), bell: bell.clone() })
    }
    fn take(&self) -> bool {
        core::mem::take(&mut self.ready.lock().unwrap())
    }
}
impl Wake for Flag {
    fn wake(self: Arc<Self>) {
        *self.ready.lock().unwrap() = true;
        self.bell.ring();
    }
}
type Task = Pin<Box<dyn Future<Output = ()>>>;
struct Entry {
    flag: Arc<Flag>,
    /// Empty while the task is being polled, and after it ended.
    task: RefCell<Option<Task>>,
}
#[derive(Default)]
struct Pool {
    tasks: RefCell<Vec<Rc<Entry>>>,
    /// Tasks added by [`spawn_local`] since the executors last ran.
    starting: Cell<usize>,
    bell: Arc<Bell>,
}
impl Pool {
    fn add(&self, task: Task) {
        let entry = Entry { flag: Flag::new(&self.bell), task: RefCell::new(Some(task)) };
        self.tasks.borrow_mut().push(Rc::new(entry));
    }
    /// Polls every task that is ready, once, in the order of spawning. False if there was none.
    fn poll_once(&self) -> bool {
        self.starting.set(0);
        let tasks = self.tasks.borrow().clone();
        let mut any = false;
        for entry in tasks {
            // A task that polls this pool from inside its own poll is skipped.
            let Some(mut task) = entry.task.borrow_mut().take() else { continue };
            if entry.flag.take() {
                any = true;
                let waker = Waker::from(entry.flag.clone());
                if task.as_mut().poll(&mut Context::from_waker(&waker)).is_ready() {
                    self.tasks.borrow_mut().retain(|e| !Rc::ptr_eq(e, &entry));
                    continue;
                }
            }
            *entry.task.borrow_mut() = Some(task);
        }
        any
    }
}
std::thread_local! { static POOL: Rc<Pool> = Rc::default(); }
fn pool() -> Rc<Pool> {
    POOL.with(Rc::clone)
}

/// Tasks sent to a running executor, and its bell.
type Inbox = (Vec<Box<dyn FnOnce() -> Task + Send>>, Arc<Bell>);
static INBOXES: Mutex<[Option<Inbox>; Exec::COUNT]> = Mutex::new([const { None }; Exec::COUNT]);

/// Spawns on the executor it was made for. Its futures need not be `Send`.
#[derive(Clone, Copy)]
pub struct LocalSpawner(core::marker::PhantomData<*const ()>);
impl LocalSpawner {
    pub fn spawn(&self, future: impl Future<Output = ()> + 'static) -> EspResult {
        pool().add(Box::pin(future));
        Ok(())
    }
}
fn local_spawner() -> LocalSpawner {
    LocalSpawner(core::marker::PhantomData)
}
/// Starts an executor. `init` runs on it first and can spawn futures that are not `Send`.
pub fn start(exec: Exec, init: impl FnOnce(LocalSpawner) + Send + 'static) -> EspResult {
    if time::fake::is_manual() {
        init(local_spawner());
        return Ok(());
    }
    let (running, started) = std::sync::mpsc::channel();
    let run = move || {
        let pool = pool();
        if exec == Exec::Worker {
            pool.add(Box::pin(jobs::run_queue()));
        }
        init(local_spawner());
        INBOXES.lock().unwrap()[exec as usize] = Some((Vec::new(), pool.bell.clone()));
        running.send(()).unwrap();
        loop {
            let new = INBOXES.lock().unwrap()[exec as usize].as_mut().map(|i| core::mem::take(&mut i.0));
            for make in new.into_iter().flatten() {
                pool.add(make());
            }
            while pool.poll_once() {}
            pool.bell.wait();
        }
    };
    let name = exec.name().to_str().unwrap().into();
    std::thread::Builder::new().name(name).stack_size(16 << 20).spawn(run).map_err(|_| EspErr::NO_MEM)?;
    started.recv().map_err(|_| EspErr::FAIL)
}
/// Spawns a permanent task on an executor that runs.
pub fn spawn(exec: Exec, future: impl Future<Output = ()> + Send + 'static) -> EspResult {
    add(exec, move || future)
}
/// Spawns a permanent task whose future is not `Send`. `make` runs on the executor soon. Fails if [`MAX_STARTING`]
/// others wait for that.
pub fn spawn_local<F: Future<Output = ()> + 'static>(
    exec: Exec,
    make: impl FnOnce() -> F + Send + 'static,
) -> EspResult {
    let starting = if time::fake::is_manual() {
        // Nothing has polled a new task yet, so on the device it would still wait for its executor.
        pool().starting.replace(pool().starting.get() + 1)
    } else {
        INBOXES.lock().unwrap()[exec as usize].as_ref().map_or(0, |inbox| inbox.0.len())
    };
    if starting >= MAX_STARTING { Err(EspErr::NO_MEM) } else { add(exec, make) }
}
fn add<F: Future<Output = ()> + 'static>(exec: Exec, make: impl FnOnce() -> F + Send + 'static) -> EspResult {
    if time::fake::is_manual() {
        return local_spawner().spawn(make());
    }
    let mut inboxes = INBOXES.lock().unwrap();
    let (new, bell) = inboxes[exec as usize].as_mut().ok_or(EspErr::INVALID_STATE)?;
    new.push(Box::new(move || Box::pin(make())));
    bell.ring();
    Ok(())
}
/// Runs `f`, which may block, on `Worker`. Jobs run one after the other. A dropped future does not stop its job.
/// With the manual clock `f` runs here, after the other ready tasks.
pub async fn on_worker<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> R {
    if time::fake::is_manual() {
        embassy_futures::yield_now().await;
        return f();
    }
    jobs::queue(f).await
}
/// Runs `f`, which may block, on a thread of its own with `stack` bytes of internal RAM.
/// With the manual clock `f` runs here, after the other ready tasks.
pub async fn run_blocking<R: Send + 'static>(
    name: &'static core::ffi::CStr,
    _stack: u32,
    f: impl FnOnce() -> R + Send + 'static,
) -> EspResult<R> {
    if time::fake::is_manual() {
        embassy_futures::yield_now().await;
        return Ok(f());
    }
    let (job, result) = jobs::pack(f);
    let name = name.to_str().unwrap().into();
    std::thread::Builder::new().name(name).stack_size(16 << 20).spawn(job).map_err(|_| EspErr::NO_MEM)?;
    Ok(result.await)
}
/// [`run_blocking`] with a stack in PSRAM, for jobs that never touch the flash.
pub async fn run_blocking_on<R: Send + 'static>(
    _stack: &'static super::task::PsramStack,
    name: &'static core::ffi::CStr,
    bytes: u32,
    f: impl FnOnce() -> R + Send + 'static,
) -> EspResult<R> {
    run_blocking(name, bytes, f).await
}
/// Runs a future on the calling thread. Only for early boot and inside [`run_blocking`], never on an executor.
/// With the manual clock the other tasks run too, and time moves on when all of them wait.
pub fn block_on<R>(future: impl Future<Output = R>) -> R {
    let manual = time::fake::is_manual();
    let pool = pool();
    let flag = Flag::new(&pool.bell);
    let waker = Waker::from(flag.clone());
    let mut future = pin!(future);
    loop {
        if flag.take()
            && let Poll::Ready(result) = future.as_mut().poll(&mut Context::from_waker(&waker))
        {
            return result;
        }
        if !manual {
            pool.bell.wait();
        } else if !pool.poll_once() && !*flag.ready.lock().unwrap() {
            assert!(time::fake::advance_to_next(i64::MAX), "every task waits, and no timer is set");
        }
    }
}
/// Test controls. They need the manual clock.
pub mod fake {
    use super::*;
    /// Adds a task. It is first polled by the next `run_...` or `block_on`.
    pub fn spawn(future: impl Future<Output = ()> + 'static) {
        pool().add(Box::pin(future));
    }
    /// Polls until every task waits. The clock stands still.
    pub fn run_until_idle() {
        let pool = pool();
        let mut rounds = 0;
        while pool.poll_once() {
            rounds += 1;
            assert!(rounds < 100_000, "a task never waits");
        }
    }
    /// Runs the tasks for `ms` milliseconds of the manual clock, with every timer at its exact time.
    pub fn run_for_ms(ms: u64) {
        run_for_us(ms * 1000);
    }
    pub fn run_for_us(us: u64) {
        let end = time::now_us() + us as i64;
        run_until_idle();
        while time::fake::advance_to_next(end) {
            run_until_idle();
        }
        time::fake::advance_us((end - time::now_us()).max(0) as u64);
    }
    pub use super::block_on;
    /// Number of tasks that have not ended.
    pub fn task_count() -> usize {
        pool().tasks.borrow().len()
    }
    /// Drops all tasks of this thread.
    pub fn reset() {
        let tasks = core::mem::take(&mut *pool().tasks.borrow_mut());
        drop(tasks);
        pool().starting.set(0);
    }
}
