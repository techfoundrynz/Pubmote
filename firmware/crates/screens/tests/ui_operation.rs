//! Port of tests/radio/ui_operation_test.cpp (the overlay part; the reset steps
//! of that file belong to `radio_session`).
use pm_hal::{EspErr, EspResult};
use pm_screens::{display::event_loop::fake::Ui, ui_operation::*};
use pm_services::radio_session::{SessionDone, SessionWork};
use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicU32, Ordering::SeqCst},
};

static PENDING: Mutex<Option<(SessionWork, SessionDone)>> = Mutex::new(None);
static SUBMIT_RESULT: Mutex<EspResult> = Mutex::new(Ok(()));
static ON_WORKER: AtomicBool = AtomicBool::new(false);
static SLEEP_RESETS: AtomicU32 = AtomicU32::new(0);

fn setup() -> Ui {
    *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *SUBMIT_RESULT.lock().unwrap() = Ok(());
    SLEEP_RESETS.store(0, SeqCst);
    TEST_HOOKS.set(Some(TestHooks {
        radio_session_run: |work, done| {
            assert!(!ON_WORKER.load(SeqCst));
            (*SUBMIT_RESULT.lock().unwrap())?;
            assert!(PENDING.lock().unwrap().replace((work, done)).is_none());
            Ok(())
        },
        reset_sleep_timer: || {
            SLEEP_RESETS.fetch_add(1, SeqCst);
        },
    }));
    Ui::new()
}
/// Runs the submitted work on another thread, as the radio worker does.
fn run_worker() {
    let (work, done) = PENDING.lock().unwrap().take().expect("no work was submitted");
    ON_WORKER.store(true, SeqCst);
    std::thread::spawn(move || done(pm_hal::exec::block_on(work))).join().unwrap();
    ON_WORKER.store(false, SeqCst);
}
fn submitted() -> bool {
    PENDING.lock().unwrap().is_some()
}
fn must_not_run() -> Work {
    Box::pin(async { panic!("this work must not run") })
}

#[test]
fn work_runs_on_the_worker_and_completion_waits_for_the_overlay() {
    let _g = pm_hal::fake::start();
    let ui = setup();
    static WORK: AtomicU32 = AtomicU32::new(0);
    static DONE: AtomicU32 = AtomicU32::new(0);
    ui.state().set_show_confirm_dialog(true);
    assert!(ui_operation_start(
        "Switching radio...",
        Box::pin(async {
            assert!(ON_WORKER.load(SeqCst) && ui_processing_active());
            WORK.fetch_add(1, SeqCst);
            Ok(())
        }),
        Some(Box::new(|| {
            assert!(!ON_WORKER.load(SeqCst) && !ui_processing_active());
            DONE.fetch_add(1, SeqCst);
        })),
    ));
    assert!(ui_processing_active());
    assert_eq!(ui.state().get_processing_message(), "Switching radio...");
    assert!(!ui.state().get_show_confirm_dialog());
    assert!(!ui_operation_start("Duplicate", must_not_run(), None));
    assert_eq!((WORK.load(SeqCst), submitted(), SLEEP_RESETS.load(SeqCst)), (0, false, 1));
    // The overlay is drawn before the work starts.
    ui.advance_ms(99);
    assert!(ui.state().get_processing() && !submitted());
    ui.advance_ms(1);
    assert!(submitted() && WORK.load(SeqCst) == 0);
    run_worker();
    assert_eq!((WORK.load(SeqCst), DONE.load(SeqCst)), (1, 0));
    assert!(ui_processing_active());
    ui.run_pending();
    // A quick operation still waits out the 500 ms minimum.
    ui.advance_ms(399);
    assert!(ui_processing_active() && ui.state().get_processing() && DONE.load(SeqCst) == 0);
    ui.advance_ms(1);
    assert!(!ui_processing_active() && !ui.state().get_processing());
    assert_eq!(DONE.load(SeqCst), 1);
    assert_eq!(ui.state().get_operation_error(), "");
}

#[test]
fn failed_work_shows_an_error_and_skips_completion() {
    let _g = pm_hal::fake::start();
    let ui = setup();
    let never = || panic!("completion after a failure");
    assert!(ui_operation_start("Saving...", Box::pin(async { Err(EspErr::TIMEOUT) }), Some(Box::new(never))));
    ui.advance_ms(100);
    run_worker();
    ui.advance_ms(400);
    assert!(!ui_processing_active());
    assert_ne!(ui.state().get_operation_error(), "");
}

#[test]
fn failed_submission_shows_an_error() {
    let _g = pm_hal::fake::start();
    let ui = setup();
    *SUBMIT_RESULT.lock().unwrap() = Err(EspErr::TIMEOUT);
    ui.state().set_operation_error("Old error".into());
    assert!(ui_operation_start("Queued...", must_not_run(), None));
    assert_eq!(ui.state().get_operation_error(), "");
    ui.advance_ms(100);
    assert!(ui_processing_active() && !submitted());
    ui.advance_ms(400);
    assert!(!ui_processing_active() && !submitted());
    assert_ne!(ui.state().get_operation_error(), "");
}

#[test]
fn restart_waits_for_the_worker_and_the_overlay() {
    let _g = pm_hal::fake::start();
    let ui = setup();
    pm_hal::fake::exec::spawn(pm_services::restart::restart_task());
    ui_restart();
    assert!(ui.state().get_processing());
    assert_eq!(ui.state().get_processing_message(), "Restarting...");
    ui.advance_ms(100);
    run_worker();
    ui.run_pending();
    ui.advance_ms(399);
    assert_eq!(pm_hal::fake::system::restarts(), 0);
    assert!(ui_processing_active());
    let restarted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        ui.advance_ms(1);
        ui.run_pending(); // `System` restarts, after the unsaved settings.
    }));
    assert!(restarted.is_err());
    assert_eq!(pm_hal::fake::system::restarts(), 1);
    assert!(!ui_processing_active());
}

#[test]
fn slow_work_is_dismissed_at_once() {
    let _g = pm_hal::fake::start();
    let ui = setup();
    assert!(ui_operation_start("Slow...", Box::pin(async { Ok(()) }), None));
    ui.advance_ms(100);
    ui.advance_ms(510);
    run_worker();
    assert!(ui_processing_active());
    ui.run_pending();
    assert!(!ui_processing_active());
}

// Not in the C++ test: the quiet saves.
#[test]
fn quiet_saves_collapse_and_run_before_an_operation() {
    let _g = pm_hal::fake::start();
    let ui = setup();
    static SAVES: AtomicU32 = AtomicU32::new(0);
    let first: fn() -> EspResult = || panic!("an older save must be replaced");
    let save: fn() -> EspResult = || {
        SAVES.fetch_add(1, SeqCst);
        Ok(())
    };
    ui_save_quietly(first);
    ui.advance_ms(700);
    ui_save_quietly(save);
    ui.advance_ms(749);
    assert!(!submitted());
    ui.advance_ms(1);
    assert!(submitted() && !ui_processing_active());
    // Tapped again while the save is running: one more save, after this one.
    ui_save_quietly(save);
    ui.advance_ms(800);
    run_worker();
    assert!(!submitted());
    ui.run_pending();
    assert!(submitted());
    run_worker();
    ui.run_pending();
    assert_eq!(SAVES.load(SeqCst), 2);
    // An operation sends a waiting save first.
    ui_save_quietly(|| Err(EspErr::FAIL));
    assert!(ui_operation_start("Working...", Box::pin(async { Ok(()) }), None));
    assert!(submitted());
    run_worker();
    ui.run_pending();
    assert_ne!(ui.state().get_operation_error(), "", "a failed quiet save is shown");
}
