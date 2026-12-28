//! UI-task entry points. `work` runs in the radio session task and must not touch Slint;
//! `completed` runs on the UI task once the overlay is gone.
use crate::{
    display::event_loop::invoke_from_event_loop,
    remote::{
        radio_session::{SessionDone, SessionWork},
        restart::restart_remote,
    },
    ui::{slint_window::get_slint_window, ui_local::ui_local},
};
use alloc::boxed::Box;
use core::{
    cell::Cell,
    sync::atomic::{AtomicBool, Ordering::SeqCst},
    time::Duration,
};
use pm_hal::{EspResult, Exec, exec};
use pm_ui::{
    UiState,
    slint::{ComponentHandle, Timer, TimerMode},
};

pub type Work = SessionWork;
pub type Completed = Option<Box<dyn FnOnce() + Send>>;

/// Tests can replace the worker and the sleep timer, to control when work runs
/// and to make a submission fail.
#[cfg(not(target_os = "none"))]
#[derive(Clone, Copy)]
pub struct TestHooks {
    pub radio_session_run: fn(SessionWork, SessionDone) -> EspResult,
    pub reset_sleep_timer: fn(),
}
#[cfg(not(target_os = "none"))]
pub static TEST_HOOKS: pm_hal::sync::Critical<Option<TestHooks>> = pm_hal::sync::Critical::new(None);

fn radio_session_run(work: SessionWork, done: SessionDone) -> EspResult {
    #[cfg(not(target_os = "none"))]
    if let Some(hooks) = TEST_HOOKS.get() {
        return (hooks.radio_session_run)(work, done);
    }
    crate::remote::radio_session::radio_session_run(work, done)
}
fn reset_sleep_timer() {
    #[cfg(not(target_os = "none"))]
    if let Some(hooks) = TEST_HOOKS.get() {
        return (hooks.reset_sleep_timer)();
    }
    crate::remote::sleep_timer::reset_sleep_timer()
}

const SAVE_FAILED: &str = "The setting could not be saved. Please try again.";
const OPERATION_FAILED: &str = "The operation could not finish. Please try again.";
const MINIMUM_US: i64 = 500_000;

static BUSY: AtomicBool = AtomicBool::new(false);
ui_local! {
    static DISPATCH_TIMER: Timer = Timer::default();
    static DISMISS_TIMER: Timer = Timer::default();
    static SHOWN_AT_US: Cell<i64> = Cell::new(0);
    // Quiet saves, UI thread only. The latest request wins; at most one is queued.
    static QUIET_TIMER: Timer = Timer::default();
    static QUIET_WORK: Cell<Option<fn() -> EspResult>> = Cell::new(None);
    static QUIET_IN_FLIGHT: Cell<bool> = Cell::new(false);
}

fn show_error(text: &str) {
    if let Some(window) = get_slint_window() {
        window.global::<UiState>().set_operation_error(text.into());
    }
}
fn quiet_done(result: EspResult) {
    invoke_from_event_loop(move || {
        QUIET_IN_FLIGHT.with(|q| q.set(false));
        if result.is_err() {
            show_error(SAVE_FAILED);
        }
        // Tapped again while saving and the debounce has already expired
        if QUIET_WORK.with(|w| w.get()).is_some() && !QUIET_TIMER.with(|t| t.running()) {
            quiet_dispatch();
        }
    });
}
fn quiet_dispatch() {
    if QUIET_IN_FLIGHT.with(|q| q.get()) {
        return;
    }
    let Some(work) = QUIET_WORK.with(|w| w.take()) else { return };
    QUIET_IN_FLIGHT.with(|q| q.set(true));
    if let Err(e) = radio_session_run(Box::pin(exec::on_worker(work)), Box::new(quiet_done)) {
        quiet_done(Err(e));
    }
}
/// Safe on any task.
fn finish(result: EspResult, completed: Completed) {
    invoke_from_event_loop(move || {
        ui_processing_end(Some(Box::new(move || match (result, completed) {
            (Ok(()), Some(completed)) => completed(),
            (Ok(()), None) => {}
            (Err(_), _) => show_error(OPERATION_FAILED),
        })));
    });
}
fn dismiss(completed: Completed) {
    BUSY.store(false, SeqCst);
    if let Some(window) = get_slint_window() {
        window.global::<UiState>().set_processing(false);
    }
    if let Some(completed) = completed {
        completed();
    }
}

pub fn ui_operation_start(message: &str, work: Work, completed: Completed) -> bool {
    if !ui_processing_begin(message) {
        return false;
    }
    // Queue any pending quiet save first; the worker runs in order, so it can't
    // land after a reset or be lost to a shutdown.
    ui_save_quietly_flush();
    let mut job = Some((work, completed));
    // Let the overlay reach the panel before flash/radio work begins.
    DISPATCH_TIMER.with(|t| {
        t.start(TimerMode::SingleShot, Duration::from_millis(100), move || {
            let Some((work, completed)) = job.take() else { return };
            // A failed submission drops the callback without calling it, and
            // `completed` only ever runs after a success, so it can go with it.
            if let Err(e) = radio_session_run(work, Box::new(move |result| finish(result, completed))) {
                finish(Err(e), None);
            }
        })
    });
    true
}
pub fn ui_processing_begin(message: &str) -> bool {
    if BUSY.swap(true, SeqCst) {
        return false;
    }
    SHOWN_AT_US.with(|s| s.set(pm_hal::time::now_us()));
    reset_sleep_timer();
    if let Some(window) = get_slint_window() {
        let state = window.global::<UiState>();
        state.set_show_confirm_dialog(false);
        state.set_operation_error("".into());
        state.set_processing_message(message.into());
        state.set_processing(true);
    }
    true
}
/// Keeps the overlay visible for at least 500 ms.
pub fn ui_processing_end(completed: Completed) {
    let elapsed = pm_hal::time::now_us() - SHOWN_AT_US.with(|s| s.get());
    if ui_processing_active() && elapsed < MINIMUM_US {
        let remaining = (MINIMUM_US - elapsed + 999) / 1000;
        let mut completed = Some(completed);
        DISMISS_TIMER.with(|t| {
            t.start(TimerMode::SingleShot, Duration::from_millis(remaining as u64), move || {
                if let Some(completed) = completed.take() {
                    dismiss(completed);
                }
            })
        });
    } else {
        dismiss(completed);
    }
}
pub fn ui_processing_active() -> bool {
    BUSY.load(SeqCst)
}
/// Debounced save without the overlay; only a failure is shown.
pub fn ui_save_quietly(work: fn() -> EspResult) {
    QUIET_WORK.with(|w| w.set(Some(work)));
    QUIET_TIMER.with(|t| t.start(TimerMode::SingleShot, Duration::from_millis(750), quiet_dispatch));
}
pub fn ui_save_quietly_flush() {
    QUIET_TIMER.with(|t| t.stop());
    quiet_dispatch();
}
pub fn ui_restart() {
    let restart = || {
        // The UI cannot wait for the flash.
        if exec::spawn(Exec::System, async { restart_remote().await }).is_err() {
            pm_hal::system::restart();
        }
    };
    ui_operation_start("Restarting...", Box::pin(async { Ok(()) }), Some(Box::new(restart)));
}

/// Forgets a running operation, for the next test on this thread.
#[cfg(not(target_os = "none"))]
pub(crate) fn reset_for_test() {
    BUSY.store(false, SeqCst);
    DISPATCH_TIMER.with(|t| t.stop());
    DISMISS_TIMER.with(|t| t.stop());
    QUIET_TIMER.with(|t| t.stop());
    QUIET_WORK.with(|w| w.set(None));
    QUIET_IN_FLIGHT.with(|q| q.set(false));
}
