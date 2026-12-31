//! The Extras screen: who may start the dangerous actions, the
//! confirmation, a failed reset, and USB that arrives in between.
use super::support::*;
use core::panic::AssertUnwindSafe;
use pm_board::PMU_SY6970;
use pm_core::telemetry_types::RemoteChargeState;
use pm_hal::{EspErr, exec::block_on, fake, sync::Critical, system::Restarted, task::Wdt};
use pm_services::{charge::charge_driver::RemotePowerState, powermanagement};
use pm_ui::Screen;
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};

static USB: Critical<bool> = Critical::new(false);
static SHIPMENTS: AtomicU32 = AtomicU32::new(0);

/// Sets what the charger says, and what the power task has already read of it.
fn usb(connected: bool) {
    let mut deps = powermanagement::fake::real_deps();
    deps.get_power_state = || {
        Box::pin(async {
            RemotePowerState {
                voltage: 4000,
                charge_state: RemoteChargeState::NotCharging,
                current: 0,
                is_powered: USB.get(),
                is_fault: false,
            }
        })
    };
    deps.charge_driver_enter_shipping_mode = || {
        SHIPMENTS.fetch_add(1, SeqCst);
        Box::pin(async { Err(EspErr::FAIL) })
    };
    deps.buzzer_set_tone = |_, _| {};
    deps.led_set_effect_none = || {};
    deps.display_off = || Box::pin(async {});
    deps.buzzer_deinit = || Box::pin(async {});
    deps.led_deinit = || Box::pin(async {});
    deps.haptic_deinit = || Box::pin(async {});
    deps.imu_deinit = || Box::pin(async {});
    powermanagement::fake::reset(deps);
    USB.set(connected);
    if connected {
        block_on(powermanagement::fake::check_pmu_should_wake(14, false, &Wdt::new(c"test")));
    }
}
/// Lets the power task do what was asked. True if the remote went off.
fn run_power_task() -> bool {
    let before = SHIPMENTS.load(SeqCst);
    let task = AssertUnwindSafe(|| block_on(powermanagement::fake::handle_shipping_request(&Wdt::new(c"test"))));
    if let Err(panic) = std::panic::catch_unwind(task) {
        // The fake charger cannot cut the power, so the remote restarts.
        assert!(panic.is::<Restarted>());
    }
    SHIPMENTS.load(SeqCst) > before
}
/// Runs until the UI restarts the remote.
fn restarts(app: &App, ms: u64) -> bool {
    let restarts = fake::system::restarts();
    let _ = std::panic::catch_unwind(AssertUnwindSafe(|| app.ui.advance_ms(ms)));
    fake::system::restarts() > restarts
}

#[test]
fn factory_reset_is_confirmed_once_and_restarts_only_after_success() {
    let _g = fake::start();
    let app = App::new();
    usb(false);
    app.open(Screen::About);
    app.state().invoke_extras_factory_reset(); // About cannot start a hidden action.
    assert_eq!(app.dialog(), None);
    app.state().invoke_open_extras();
    app.assert_screen(Screen::Extras);

    app.state().invoke_extras_factory_reset();
    assert_eq!(app.dialog().as_deref(), Some("Factory reset"));
    assert_eq!(app.state().get_confirm_dialog_message(), "This will wipe all settings. Proceed?");
    app.assert_idle();
    app.reject();
    assert_eq!(app.dialog(), None);
    app.accept(); // Nothing is pending.
    app.assert_idle();

    app.state().invoke_extras_factory_reset();
    app.accept();
    assert_eq!(app.dialog(), None);
    app.accept(); // The confirmation counts once.
    app.operate_with("Resetting settings...", Err(EspErr::FAIL));
    assert_eq!(fake::system::restarts(), 0); // Never after a failed reset.
    assert!(!app.state().get_operation_error().is_empty());
    app.assert_idle();

    app.state().set_operation_error("".into());
    app.state().invoke_extras_factory_reset();
    app.accept();
    app.assert_busy("Resetting settings...");
    app.ui.advance_ms(100);
    assert_eq!(run_work(), Ok(()));
    assert!(!restarts(&app, 399));
    assert!(restarts(&app, 1));
}

#[test]
fn shipping_mode_needs_a_charger_chip_and_no_usb() {
    let _g = fake::start();
    let app = App::new();
    usb(false);
    app.open(Screen::About);
    app.state().invoke_open_extras();
    app.assert_screen(Screen::Extras);
    if !PMU_SY6970 {
        app.state().invoke_extras_shipping_mode();
        assert_eq!(app.dialog(), None);
        assert!(!app.state().get_shipping_mode_supported());
        return;
    }
    assert!(app.state().get_shipping_mode_supported() && app.state().get_shipping_mode_available());

    usb(true);
    app.state().invoke_extras_refresh();
    assert!(!app.state().get_shipping_mode_available());
    app.state().invoke_extras_shipping_mode();
    assert_eq!(app.dialog(), None);
    assert_eq!(app.state().get_boot_notice(), "Unplug USB before entering shipping mode.");
    app.state().set_boot_notice("".into());

    usb(false);
    app.state().invoke_extras_refresh();
    app.state().invoke_extras_shipping_mode();
    assert_eq!(app.dialog().as_deref(), Some("Shipping mode"));
    assert_eq!(app.state().get_confirm_dialog_variant(), "standard");
    app.reject();
    app.assert_idle();
    assert!(!run_power_task());

    // USB arrives during the confirmation.
    app.state().invoke_extras_shipping_mode();
    usb(true);
    app.accept();
    app.operate("Preparing for storage...").unwrap();
    assert!(!run_power_task());
    assert_eq!(app.state().get_boot_notice(), "Unplug USB before entering shipping mode.");
    app.state().set_boot_notice("".into());

    // USB arrives after the last check of the UI: the power task refuses.
    usb(false);
    app.state().invoke_extras_shipping_mode();
    app.accept();
    app.operate("Preparing for storage...").unwrap();
    USB.set(true);
    assert!(!run_power_task());
    app.state().invoke_extras_refresh();
    assert_eq!(app.state().get_boot_notice(), "Shipping mode failed. Unplug USB and try again.");
    app.state().set_boot_notice("".into());
    app.state().invoke_extras_refresh();
    assert_eq!(app.state().get_boot_notice(), ""); // Shown once.

    usb(false);
    app.state().invoke_extras_shipping_mode();
    app.accept();
    assert_eq!(app.dialog(), None);
    app.operate("Preparing for storage...").unwrap();
    assert!(run_power_task());
}

#[test]
fn leaving_the_screen_drops_the_pending_action() {
    let _g = fake::start();
    let app = App::new();
    usb(false);
    app.open(Screen::About);
    app.state().invoke_open_extras();
    app.assert_screen(Screen::Extras);
    app.state().invoke_extras_factory_reset();
    app.open(Screen::About);
    assert_eq!(app.dialog(), None);
    app.accept();
    app.assert_idle();
    app.state().invoke_open_extras();
    app.assert_screen(Screen::Extras);
    app.accept(); // A new visit starts without an action.
    app.assert_idle();
    app.state().invoke_extras_back();
    app.assert_screen(Screen::About);
    app.open(Screen::Menu);
    app.state().invoke_open_extras(); // Only About leads here.
    app.state().invoke_extras_back();
    app.assert_screen(Screen::Menu);
}

#[test]
fn extras_games_and_pets_lead_back_the_way_they_came() {
    let _g = fake::start();
    let app = App::new();
    app.open(Screen::About);
    app.state().invoke_open_extras();
    app.assert_screen(Screen::Extras);
    app.state().invoke_open_games();
    app.assert_screen(Screen::Games);
    app.operate("Loading games...").unwrap();
    app.state().invoke_games_back();
    app.assert_screen(Screen::Extras);
    app.state().invoke_open_pets();
    app.assert_screen(Screen::Pets);
    app.state().invoke_pets_back();
    app.assert_screen(Screen::Extras);
    app.state().invoke_extras_back();
    app.assert_screen(Screen::About);
}
