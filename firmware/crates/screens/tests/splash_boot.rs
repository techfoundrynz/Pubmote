//! How long the splash screen stays, with the real window, charge screen and power state.
use pm_control::comms::CommsType;
use pm_core::telemetry_types::RemoteChargeState;
use pm_hal::{ResetReason, exec::block_on, fake};
use pm_screens::{
    display::event_loop::fake::Ui, screens::stats_screen::handle_splash_exit, ui::navigation::ui_navigation_finish_boot,
};
use pm_services::{
    charge::charge_driver::RemotePowerState,
    powermanagement,
    radio_session::radio_start,
    restart::{pair_after_restart, take_pairing_request},
};
use pm_ui::Screen;

fn boot_ends() -> usize {
    pm_hal::fake::log::lines().iter().filter(|l| l.contains("Splash screen finished")).count()
}
fn window(minimum_elapsed: bool) -> Ui {
    pm_hal::fake::log::reset();
    let ui = Ui::new();
    ui.state().set_screen(Screen::Splash);
    ui.state().set_splash_minimum_elapsed(minimum_elapsed);
    ui
}

/// One test, because the charge screen keeps its state for the whole session.
#[test]
fn splash_waits_for_the_minimum_time_and_for_boot() {
    let _g = pm_hal::fake::start();
    // A slow radio keeps the splash up after its minimum timer has fired.
    let ui = window(true);
    handle_splash_exit();
    ui.run_pending();
    assert_eq!((ui.state().get_screen(), boot_ends()), (Screen::Splash, 0));
    ui_navigation_finish_boot();
    assert!(!ui.state().get_boot_ready()); // The boot worker dispatches; it never changes the UI itself.
    ui.run_pending();
    assert_eq!((ui.state().get_screen(), boot_ends()), (Screen::Stats, 1));
    drop(ui);

    // A fast radio and early taps still cannot bypass the visible minimum.
    let ui = window(false);
    ui_navigation_finish_boot();
    handle_splash_exit();
    ui.run_pending();
    assert!(ui.state().get_boot_ready());
    assert_eq!((ui.state().get_screen(), boot_ends()), (Screen::Splash, 0));
    ui.state().set_splash_minimum_elapsed(true);
    handle_splash_exit();
    handle_splash_exit();
    ui.run_pending();
    assert_eq!((ui.state().get_screen(), boot_ends()), (Screen::Stats, 1));
    drop(ui);

    // Another screen stays.
    let ui = window(true);
    ui.state().set_screen(Screen::Menu);
    ui_navigation_finish_boot();
    ui.run_pending();
    assert_eq!((ui.state().get_screen(), boot_ends()), (Screen::Menu, 0));
    drop(ui);

    // A pairing that needed a restart goes on, once.
    let ui = window(true);
    fake::system::set_reset_reason(ResetReason::Software);
    pair_after_restart(CommsType::Espnow);
    block_on(radio_start());
    ui_navigation_finish_boot();
    ui.run_pending();
    assert_eq!((ui.state().get_screen(), boot_ends()), (Screen::Pairing, 1));
    assert!(!take_pairing_request());
    drop(ui);

    // Finishing boot preserves the charger routing and ignores later exit requests.
    let mut deps = powermanagement::fake::real_deps();
    deps.get_power_state = || {
        Box::pin(async {
            RemotePowerState {
                voltage: 4000,
                charge_state: RemoteChargeState::Charging,
                current: 500,
                is_powered: true,
                is_fault: false,
            }
        })
    };
    deps.buzzer_set_tone = |_, _| {};
    deps.stats_publish_power = |_, _, _, _| {};
    deps.stats_update = || {};
    deps.battery_mv_to_percent = |_| 50;
    deps.charge_time_sample = |_| {};
    powermanagement::fake::reset(deps);
    let watchdog = pm_hal::task::Wdt::new(c"test");
    pm_hal::exec::block_on(powermanagement::fake::check_pmu_should_wake(14, false, &watchdog));
    let ui = window(true);
    ui_navigation_finish_boot();
    ui.run_pending();
    assert_eq!((ui.state().get_screen(), boot_ends()), (Screen::Charge, 1));
    handle_splash_exit();
    ui.run_pending();
    assert_eq!((ui.state().get_screen(), boot_ends()), (Screen::Charge, 1));
}
