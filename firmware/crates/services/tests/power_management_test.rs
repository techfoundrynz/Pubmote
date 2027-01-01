//! Early wake check, wake by the charger, wake sources, shipping mode, power-on hold and the power task. The real
//! functions run; the other modules are replaced through `powermanagement::fake`.
use pm_control::{remoteinputs::ButtonEvent, stats::RemoteStats};
use pm_core::{
    telemetry_types::RemoteChargeState,
    tones::{NOTE_ERROR, NOTE_SUCCESS},
};
use pm_hal::{
    EspErr, Mode, Pull, Retained,
    fake::{self, exec},
    gpio,
    sleep::{self, DeepSleep},
    system::Restarted,
    task::Wdt,
    time::now_ms,
    wakeup,
};
use pm_services::{charge::charge_driver::RemotePowerState, powermanagement::*, wake_button_sampler::WakeButtonSample};
use pm_settings::types::*;
use std::{
    collections::VecDeque,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::Mutex,
};

const PMU: i32 = 14;
const BUTTON: i32 = 3;

/// What the other modules report, and what was called.
struct World {
    pins: InputPinSettings,
    powered: bool,
    /// Result of the charger probe before the normal start-up.
    probe_supported: bool,
    /// A computer is on the cable.
    usb_host: bool,
    sample: WakeButtonSample,
    shipping_supported: bool,
    cutoff: Result<(), EspErr>,
    cutoff_removes_power: bool,
    voltage: u16,
    /// The next readings of the voltage.
    voltages: VecDeque<u16>,
    board_state: i32,
    /// When the board sent something last.
    last_updated: fn() -> i64,
    /// The saves of the settings never end.
    saves_hang: bool,
    calls: Vec<String>,
}
static WORLD: Mutex<Option<World>> = Mutex::new(None);
fn world<R>(f: impl FnOnce(&mut World) -> R) -> R {
    f(WORLD.lock().unwrap_or_else(|e| e.into_inner()).as_mut().unwrap())
}
fn call(name: impl Into<String>) {
    let name = name.into();
    // `ACC1` feeds the charger and the I2C pull-ups on some boards.
    let rail = pm_board::ACC1_POWER.map(gpio::level);
    if name.starts_with("charger") || name == "power" {
        assert_ne!(rail, Some(false), "{name} without peripheral power");
    }
    world(|w| w.calls.push(name));
}
fn calls() -> Vec<String> {
    world(|w| w.calls.clone())
}
fn count(name: &str) -> usize {
    calls().iter().filter(|c| c.starts_with(name)).count()
}
struct PowerRemoved;
fn wdt() -> Wdt {
    Wdt::new(c"test")
}

/// A replaced function that waits: it does its work when it is polled.
fn later<T: 'static>(f: impl FnOnce() -> T + 'static) -> steps::Wait<T> {
    Box::pin(async { f() })
}
fn deps(pmu_int: Option<i32>) -> Deps {
    Deps {
        pmu_int,
        battery_mv_to_percent: |_| 50,
        buzzer_deinit: || later(|| call("buzzer_deinit")),
        buzzer_set_tone: |frequency, ms| call(format!("tone {frequency} {ms}")),
        charge_driver_deinit: || later(|| call("charger_deinit")),
        charge_driver_enter_shipping_mode: || {
            later(|| {
                call("charger_cutoff");
                let (result, removed) = world(|w| (w.cutoff, w.cutoff_removes_power));
                if result.is_ok() && removed {
                    std::panic::panic_any(PowerRemoved);
                }
                result
            })
        },
        charge_driver_init: || {
            later(|| {
                call("charger_init");
                Ok(())
            })
        },
        charge_driver_probe_wake_power: || {
            later(|| {
                call("probe");
                world(|w| w.probe_supported.then_some(w.powered))
            })
        },
        charge_driver_supports_shipping_mode: || world(|w| w.shipping_supported),
        charge_time_init: || {},
        charge_time_sample: |_| {},
        connection_update_state: |_| {
            assert!(power_management_is_shutting_down(), "or it gives a connection alert");
            call("disconnect")
        },
        display_off: || later(|| call("display_off")),
        enter_protection_mode: || later(|| call("protection")),
        get_power_state: || {
            later(|| {
                call("power");
                world(|w| {
                    w.voltage = w.voltages.pop_front().unwrap_or(w.voltage);
                    RemotePowerState {
                        voltage: w.voltage,
                        charge_state: RemoteChargeState::NotCharging,
                        current: 0,
                        is_powered: w.powered,
                        is_fault: false,
                    }
                })
            })
        },
        haptic_deinit: || later(|| call("haptic_deinit")),
        haptic_vibrate: |_| call("vibrate"),
        imu_deinit: || later(|| call("imu_deinit")),
        input_pins_button_enabled: || world(|w| w.pins.btn1_gpio >= 0),
        led_deinit: || later(|| call("led_deinit")),
        led_set_effect_none: || {},
        register_primary_button_cb: |event, _| call(format!("bind {event:?}")),
        reset_sleep_timer: || call("reset_sleep_timer"),
        settings_flush: || {
            Box::pin(async {
                call("settings_flush");
                if world(|w| w.saves_hang) {
                    core::future::pending::<()>().await;
                }
            })
        },
        settings_get_pins: || world(|w| w.pins),
        stats_publish_power: |_, _, _, _| {},
        stats_snapshot: || {
            world(|w| RemoteStats { last_updated: (w.last_updated)(), ..stats(w.voltage, w.board_state) })
        },
        stats_update: || {},
        unregister_primary_button_cb: |event| call(format!("unbind {event:?}")),
        usb_connected: || later(|| world(|w| w.usb_host)),
        wake_button_sampler_result: || world(|w| w.sample),
    }
}
fn stats(voltage: u16, state: i32) -> RemoteStats {
    RemoteStats {
        last_updated: 0,
        speed: 0.0,
        max_speed: 0.0,
        duty_cycle: 0,
        phase_utilization: 0,
        battery_utilization: 0,
        battery_voltage: 0.0,
        battery_percentage: 0,
        remote_battery_voltage: voltage,
        remote_battery_percentage: 0,
        charge_state: RemoteChargeState::NotCharging,
        charge_current: 0,
        trip_distance: 0.0,
        motor_temp: 0.0,
        controller_temp: 0.0,
        signal_strength: 0,
        state,
        switch_state: 0,
        vehicle_type: 0,
    }
}
/// A remote that just started, with a released active-low button.
fn boot(pmu_int: Option<i32>) {
    fake::reset();
    *WORLD.lock().unwrap_or_else(|e| e.into_inner()) = Some(World {
        pins: InputPinSettings { js_x_gpio: -1, js_y_gpio: -1, btn1_gpio: BUTTON as i8, btn1_active_level: 0 },
        powered: false,
        probe_supported: true,
        usb_host: false,
        sample: WakeButtonSample::Unavailable,
        shipping_supported: true,
        cutoff: Ok(()),
        cutoff_removes_power: true,
        voltage: 3900,
        voltages: VecDeque::new(),
        board_state: 0,
        last_updated: || 0,
        saves_hang: false,
        calls: Vec::new(),
    });
    pm_services::powermanagement::fake::reset(deps(pmu_int));
    fake::gpio::drive(BUTTON, true);
    fake::gpio::drive(PMU, true);
    acc1_power_set_level(true);
}
use pm_services::powermanagement::fake as steps;

#[derive(PartialEq, Debug)]
enum End {
    Returned,
    Slept,
    Restarted,
    PowerOff,
}
/// Runs a future on the manual clock until it ends or the remote turns off.
fn end_of(f: impl Future) -> End {
    match catch_unwind(AssertUnwindSafe(|| exec::block_on(f))) {
        Ok(_) => End::Returned,
        Err(e) if e.is::<DeepSleep>() => End::Slept,
        Err(e) if e.is::<Restarted>() => End::Restarted,
        Err(e) if e.is::<PowerRemoved>() => End::PowerOff,
        Err(e) => std::panic::resume_unwind(e),
    }
}

// ---- The early wake check ----

async fn early_wake() {
    steps::check_early_wake(&wdt()).await;
}
/// True if the early check went back to sleep.
fn early(causes: u32, wake_pins: u64, before: bool, now: bool, sample: WakeButtonSample) -> bool {
    boot(Some(PMU));
    early_in_this_world(causes, wake_pins, before, now, sample)
}
fn early_in_this_world(causes: u32, wake_pins: u64, before: bool, now: bool, sample: WakeButtonSample) -> bool {
    fake::sleep::set_wakeup(causes, wake_pins);
    sleep::set_retained(Retained::PowerConnected, before as u32);
    world(|w| (w.powered, w.sample) = (now, sample));
    match end_of(early_wake()) {
        End::Slept => true,
        End::Returned => false,
        other => panic!("{other:?}"),
    }
}
fn retained_power() -> bool {
    sleep::retained(Retained::PowerConnected) != 0
}
#[test]
fn rejected_wakes_go_back_to_sleep_before_the_charger_starts() {
    use WakeButtonSample::*;
    let _g = fake::start();
    let (ext0, ext1) = (wakeup::EXT0, wakeup::EXT1);
    let (button, pmu) = (1u64 << BUTTON, 1u64 << PMU);
    assert!(early(ext0, button, true, true, Unavailable));
    assert!(retained_power() && power_management_is_power_connected() && count("probe") == 1);
    assert!(early(ext0, button, true, false, Unavailable));
    assert!(!retained_power());
    assert!(!early(ext0, button, false, true, Unavailable));
    assert!(early(ext1, button, true, true, Cancelled));
    assert!(!early(ext1 | ext0, button, true, true, Confirmed));
    assert_eq!(count("probe"), 0); // Deliberate button wake wins over PMU status.
    assert!(early(ext1, pmu, true, true, Unavailable));
    assert!(!early(ext1, pmu, false, true, Unavailable));
    assert!(early(ext1, pmu, true, false, Unavailable));
    assert!(!retained_power());
    assert!(!early(ext1, button | pmu, true, true, Confirmed));
    assert_eq!(count("probe"), 0);
    assert!(!early(wakeup::UNDEFINED, button, true, true, Unavailable) && count("probe") == 0);

    boot(Some(PMU));
    world(|w| w.probe_supported = false);
    assert!(!early_in_this_world(ext0, button, true, true, Unavailable));

    // Nothing but the probe ran, and the wake is armed again.
    assert!(early(ext1, button, true, true, Cancelled));
    assert_eq!(calls(), ["probe"]);
    assert_eq!(fake::ulp::armed().unwrap().gpio, BUTTON);
    let ops = fake::sleep::ops();
    assert_eq!(ops[ops.len() - 2..], [fake::sleep::Op::Ext1(button | pmu, false), fake::sleep::Op::DeepSleep]);
}

// ---- Wake by the charger ----

/// True if the remote stays on for the charger.
fn charger_wake(before_sleep: bool, current: bool) -> bool {
    boot(Some(PMU));
    sleep::set_retained(Retained::PowerConnected, !current as u32); // Qualification must use a fresh sample.
    world(|w| w.powered = current);
    match end_of(steps::check_pmu_should_wake(PMU, before_sleep, &wdt())) {
        End::Returned => true,
        End::Slept => false,
        other => panic!("{other:?}"),
    }
}
#[test]
fn only_a_new_cable_wakes_the_remote() {
    let _g = fake::start();
    // Status/fault/charge-completion interrupts cannot undo power-off on USB.
    assert!(!charger_wake(true, true));
    assert!(!power_management_woke_for_charging() && steps::feedback_suppressed() && count("tone") == 0);
    // One fresh sample for the decision; the shutdown takes a last one.
    assert_eq!(count("power"), 2);
    assert_eq!(count("vibrate"), 0);
    assert!(!charger_wake(true, true));

    // A detach records no power and sleeps; the subsequent insertion can wake.
    assert!(!charger_wake(true, false));
    assert!(!retained_power() && !power_management_woke_for_charging());
    assert!(calls().contains(&format!("tone {NOTE_ERROR} 100")));
    assert!(charger_wake(false, true));
    assert!(retained_power() && power_management_woke_for_charging() && !steps::feedback_suppressed());
    assert_eq!(calls(), ["power".to_string(), format!("tone {NOTE_SUCCESS} 100")]);

    // Unpowered faults do not wake the remote or announce a charger connection.
    assert!(!charger_wake(false, false));
    assert!(!power_management_woke_for_charging() && count("tone") == 0);
}
#[test]
fn the_charger_interrupt_gets_200_ms_to_settle() {
    let _g = fake::start();
    boot(Some(PMU));
    fake::gpio::drive(PMU, false);
    world(|w| w.powered = true);
    exec::block_on(steps::check_pmu_should_wake(PMU, false, &wdt()));
    assert_eq!(now_ms(), 200);
    assert!(fake::log::lines()[0].contains("PMU_INT did not go high within the expected time."));
}

/// In the last case only a reset or a power cycle starts the remote again.
#[test]
fn without_a_wake_source_it_still_sleeps() {
    let _g = fake::start();
    for (button, charger_done, can_wake) in
        [(BUTTON as i8, false, true), (INPUT_PIN_DISABLED, true, true), (INPUT_PIN_DISABLED, false, false)]
    {
        boot(Some(PMU));
        world(|w| w.pins.btn1_gpio = button);
        fake::gpio::drive(PMU, charger_done);
        assert_eq!(end_of(steps::enter_sleep_internal(false, &wdt())), End::Slept);
        assert_eq!(fake::sleep::can_wake(), can_wake);
        assert_eq!(fake::sleep::ops().last(), Some(&fake::sleep::Op::DeepSleep));
    }
}

// ---- Wake sources, with and without a charger interrupt ----

use fake::sleep::Op;
fn enable(pmu_int: Option<i32>, change: impl FnOnce(&mut World)) -> (pm_hal::EspResult, Vec<Op>) {
    boot(pmu_int);
    world(change);
    (steps::enable_wake(), fake::sleep::ops())
}
fn wake_sources(pmu_int: Option<i32>) {
    let (button, pmu) = (1u64 << BUTTON, 1u64 << PMU);
    let has_pmu = pmu_int.is_some();
    let mut expected = vec![Op::RtcPull(BUTTON, Pull::Up)];
    if has_pmu {
        expected.push(Op::RtcPull(PMU, Pull::Up));
    }
    expected.push(Op::Ext1(if has_pmu { button | pmu } else { button }, false));
    assert_eq!(enable(pmu_int, |_| {}), (Ok(()), expected));

    let mut expected = vec![Op::RtcPull(BUTTON, Pull::Down)];
    if has_pmu {
        expected.extend([Op::RtcPull(PMU, Pull::Up), Op::Ext0(PMU, false)]);
    }
    expected.push(Op::Ext1(button, true));
    assert_eq!(enable(pmu_int, |w| w.pins.btn1_active_level = 1), (Ok(()), expected));

    let expected = if has_pmu { vec![Op::RtcPull(PMU, Pull::Up), Op::Ext1(pmu, false)] } else { vec![] };
    assert_eq!(enable(pmu_int, |w| w.pins.btn1_gpio = INPUT_PIN_DISABLED), (Ok(()), expected));

    // An active interrupt, or a pin that cannot wake the chip, is not armed.
    let button_only = vec![Op::RtcPull(BUTTON, Pull::Up), Op::Ext1(button, false)];
    boot(pmu_int);
    fake::gpio::drive(PMU, false);
    assert_eq!((steps::enable_wake(), fake::sleep::ops()), (Ok(()), button_only.clone()));
    let digital_pin = pmu_int.map(|_| 38);
    boot(digital_pin);
    fake::gpio::drive(38, true);
    assert_eq!((steps::enable_wake(), fake::sleep::ops()), (Ok(()), button_only));

    assert_eq!(enable(pmu_int, |w| w.pins.btn1_gpio = 22), (Err(EspErr::INVALID_ARG), vec![]));

    // The hold ends before the pad goes back to the digital side.
    boot(pmu_int);
    power_management_preinit();
    let gpio_ops = fake::gpio::ops();
    assert_eq!(gpio_ops.iter().filter(|op| **op == (gpio::ALL_PADS, gpio::Op::Hold(false))).count(), 1);
    let digital = (PMU, gpio::Op::Config(Mode::Input, Pull::Up, pm_hal::Edge::None));
    assert_eq!(gpio_ops.contains(&digital), has_pmu);
    let released = if has_pmu { vec![Op::RtcHoldRelease(PMU), Op::RtcRelease(PMU)] } else { vec![] };
    assert_eq!(fake::sleep::ops(), released);
}
#[test]
fn wake_sources_with_pmu_int() {
    let _g = fake::start();
    wake_sources(Some(PMU));
}
#[test]
fn wake_sources_without_pmu_int() {
    let _g = fake::start();
    wake_sources(None);
}
/// Every control pin is driven to its off level and held.
#[test]
fn control_pins_are_held_during_sleep_and_released_at_boot() {
    let _g = fake::start();
    boot(Some(PMU));
    steps::configure_sleep_pins();
    let pins = [
        (pm_board::DISP_BL, pm_board::DISP_BL_HIGH_LEVEL == 0),
        (pm_board::HAPTIC_EN, false),
        (pm_board::LED_DATA, false),
        (pm_board::BUZZER_PWM, pm_board::BUZZER_LEVEL == 0),
        (pm_board::ACC1_POWER, pm_board::ACC1_POWER_ON_LEVEL == 0),
        (pm_board::ACC2_POWER, pm_board::ACC2_POWER_ON_LEVEL == 0),
    ];
    for (pin, off) in pins {
        let Some(pin) = pin else { continue };
        let state = fake::gpio::pin(pin);
        assert!(state.held && state.level == off && state.mode == Mode::Output && state.pull == Pull::None, "{pin}");
    }
    assert_eq!(*fake::gpio::ops().last().unwrap(), (gpio::ALL_PADS, gpio::Op::Hold(true)));
    power_management_preinit();
    for pin in pins.iter().filter_map(|p| p.0) {
        assert!(!fake::gpio::pin(pin).held);
    }
}

// ---- Shipping mode ----

#[test]
fn shipping_mode_shutdown_order_and_usb_recheck() {
    let _g = fake::start();
    boot(Some(PMU));
    // The remote asks for a restart reason only once per boot.
    assert!(!power_management_take_shipping_error());
    world(|w| w.shipping_supported = false);
    assert_eq!(power_management_enter_shipping_mode(), Err(EspErr::NOT_SUPPORTED));
    world(|w| (w.shipping_supported, w.powered) = (true, true));
    sample_power();
    assert_eq!(power_management_enter_shipping_mode(), Err(EspErr::INVALID_STATE));
    world(|w| w.powered = false);
    sample_power();
    assert_eq!(power_management_enter_shipping_mode(), Ok(()));
    world(|w| w.powered = true);
    exec::block_on(steps::handle_shipping_request(&wdt())); // USB arrived after confirmation.
    assert!(count("charger_cutoff") == 0 && count("display_off") == 0 && power_management_take_shipping_error());
    assert!(!power_management_take_shipping_error());
    world(|w| w.powered = false);
    sample_power();
    assert_eq!(power_management_enter_shipping_mode(), Ok(()));
    assert_eq!(end_of(steps::handle_shipping_request(&wdt())), End::PowerOff);
    assert!(count("charger_cutoff") == 1 && !fake::sleep::ops().contains(&Op::DeepSleep));
    let steps_taken = calls();
    let at = |name: &str| steps_taken.iter().position(|c| c == name).unwrap();
    assert!(at("display_off") < at("imu_deinit") && at("imu_deinit") < at("charger_deinit"));
    assert!(at("charger_deinit") < at("charger_cutoff"));

    // A rejected/failed cutoff restores firmware by restart, never ordinary sleep.
    let marker = 0x53484950;
    boot(Some(PMU));
    world(|w| w.cutoff = Err(EspErr::FAIL));
    assert_eq!(end_of(steps::enter_sleep_internal(true, &wdt())), End::Restarted);
    assert!(sleep::retained(Retained::ShippingError) == marker && fake::sleep::ops().is_empty());
    assert!(fake::log::lines().last().unwrap().contains("Shipping mode failed: ESP_FAIL"));
    boot(Some(PMU));
    world(|w| w.cutoff_removes_power = false);
    assert_eq!(end_of(steps::enter_sleep_internal(true, &wdt())), End::Restarted);
    assert_eq!(sleep::retained(Retained::ShippingError), marker);

    // Normal shutdown retains the usual wake configuration and does not cut battery power.
    boot(Some(PMU));
    assert_eq!(end_of(steps::enter_sleep_internal(false, &wdt())), End::Slept);
    assert!(count("charger_cutoff") == 0);
    assert_eq!(fake::sleep::ops().iter().filter(|op| matches!(op, Op::Ext1(..))).count(), 1);
    if let Some(rail) = pm_board::ACC1_POWER {
        assert!(!gpio::level(rail));
    }
}
/// A save may still wait for `Worker` when the remote turns off.
#[test]
fn saves_end_before_sleep_but_cannot_prevent_it() {
    let _g = fake::start();
    for hang in [false, true] {
        boot(Some(PMU));
        world(|w| w.saves_hang = hang);
        let start = pm_hal::time::now_us();
        assert_eq!(end_of(steps::enter_sleep_internal(false, &wdt())), End::Slept);
        let took = pm_hal::time::now_us() - start;
        assert_eq!(took >= 3_000_000, hang, "{took} us"); // 1 s for the feedback, 2 s for the saves
        assert_eq!(fake::log::lines().iter().any(|l| l.contains("Saves did not finish before sleep")), hang);
        let steps_taken = calls();
        let at = |name: &str| steps_taken.iter().position(|c| c == name).unwrap();
        assert!(at("display_off") < at("settings_flush") && at("settings_flush") < at("imu_deinit"));
    }
}
/// Updates what `power_management_is_power_connected` returns.
fn sample_power() {
    // The interrupt path reads the charger once and keeps the remote on.
    if world(|w| w.powered) {
        sleep::set_retained(Retained::PowerConnected, 0);
        assert_eq!(end_of(steps::check_pmu_should_wake(PMU, false, &wdt())), End::Returned);
    } else {
        // An early wake check stores the state and then sleeps.
        fake::sleep::set_wakeup(wakeup::EXT0, 0);
        assert_eq!(end_of(early_wake()), End::Slept);
        fake::sleep::reset();
        // The next boot.
        power_management_preinit();
        acc1_power_set_level(true);
    }
    assert_eq!(power_management_is_power_connected(), world(|w| w.powered));
}

// ---- The power-on hold ----

/// Main CPU uses the recorded verdict, never the later GPIO level or boot age.
#[test]
fn button_wake_needs_a_confirmed_verdict() {
    let _g = fake::start();
    for sample in WakeButtonSample::ALL {
        boot(Some(PMU));
        world(|w| w.sample = *sample);
        let confirmed = *sample == WakeButtonSample::Confirmed;
        assert_eq!(steps::check_button_press(), confirmed);
        assert_eq!(steps::feedback_suppressed(), !confirmed);
    }
}

// ---- The power task and the start-up ----

/// Runs `f` after this many ms, next to the task under test.
fn at_ms(ms: u32, f: fn()) {
    exec::spawn(async move {
        pm_hal::time::delay_ticks(ms).await;
        f();
    });
}
#[test]
fn a_button_held_for_10_s_forces_the_shutdown() {
    let _g = fake::start();
    boot(Some(PMU));
    fake::gpio::drive(BUTTON, false);
    // Release it long after the limit, so that the shutdown can finish.
    at_ms(10_500, || fake::gpio::drive(BUTTON, true));
    assert_eq!(end_of(power_management_task()), End::Slept);
    // The time counts from the first look that is not at time 0.
    let lines = fake::log::lines();
    assert!(lines.iter().any(|l| l.contains("W (10200) PUBMOTE-POWERMANAGEMENT: Button held for 10 s.")), "{lines:?}");
    assert_eq!(count("vibrate"), 1);
}
/// Holds the button for 40 s while the board says "running". Returns when that turned the remote off.
fn hold_during_a_ride(last_updated: fn() -> i64, ride_ms: u32) -> Option<i64> {
    use pm_core::telemetry_types::BoardState;
    boot(Some(PMU));
    world(|w| (w.board_state, w.last_updated) = (BoardState::Running as i32, last_updated));
    fake::gpio::drive(BUTTON, false);
    at_ms(ride_ms, || world(|w| w.board_state = BoardState::Startup as i32));
    at_ms(40_000, || fake::gpio::drive(BUTTON, true));
    at_ms(60_000, || std::panic::panic_any(StillOn));
    let error = catch_unwind(AssertUnwindSafe(|| exec::block_on(power_management_task()))).unwrap_err();
    let line = fake::log::lines().into_iter().find(|l| l.contains("Button held for 10 s."));
    assert_eq!(error.is::<DeepSleep>(), line.is_some());
    assert_eq!(error.is::<StillOn>(), line.is_none());
    line.map(|l| l.split(['(', ')']).nth(1).unwrap().parse().unwrap())
}
#[test]
fn a_button_held_for_10_s_does_not_turn_the_remote_off_during_a_ride() {
    let _g = fake::start();
    const LONG: u32 = 90_000;
    assert_eq!(hold_during_a_ride(now_ms, LONG), None);
    // The last telemetry said "running", but the board is silent.
    assert_eq!(hold_during_a_ride(|| 0, LONG), Some(10_200));
    let off = hold_during_a_ride(|| now_ms().min(20_000), LONG).unwrap();
    assert!((21_000..21_300).contains(&off), "{off}");
    // The ride ends with the button still held.
    let off = hold_during_a_ride(now_ms, 20_000).unwrap();
    assert!((20_000..20_300).contains(&off), "{off}");
}
#[test]
fn the_power_task_samples_every_second_and_shuts_down_on_request() {
    let _g = fake::start();
    boot(Some(PMU));
    at_ms(5_050, enter_sleep);
    assert_eq!(end_of(power_management_task()), End::Slept);
    // At 1.1, 2.2, 3.3 and 4.4 s, and once during the shutdown.
    assert_eq!(count("power"), 5);
    // The request ends the pause of 100 ms.
    assert!(fake::log::lines()[0].starts_with("I (5050) PUBMOTE-POWERMANAGEMENT: Shutdown initiated."));
}
#[test]
fn a_new_cable_is_read_within_100_ms_and_once_for_each_change() {
    let _g = fake::start();
    boot(Some(PMU));
    exec::block_on(power_management_init(&wdt()));
    let start = count("power");
    fn change(powered: bool) {
        world(|w| w.powered = powered);
        fake::gpio::drive(PMU, false);
        fake::gpio::drive(PMU, true);
    }
    exec::spawn(power_management_task());
    exec::run_for_ms(230);
    assert_eq!(count("power"), start);
    change(true);
    exec::run_for_ms(100);
    assert_eq!(count("power"), start + 1);
    assert!(power_management_is_power_connected());
    assert_eq!(calls().last().unwrap(), &format!("tone {NOTE_SUCCESS} 300"));
    // Two edges before the next look need one read.
    change(true);
    change(false);
    exec::run_for_ms(100);
    assert_eq!(count("power"), start + 2);
    assert_eq!(calls().last().unwrap(), &format!("tone {NOTE_ERROR} 300"));
}
#[test]
fn an_empty_battery_enters_protection_mode_after_the_tone() {
    let _g = fake::start();
    boot(Some(PMU));
    world(|w| w.voltage = pm_board::MIN_BATTERY_VOLTAGE - 1);
    at_ms(550, enter_sleep);
    assert_eq!(end_of(power_management_task()), End::Slept);
    assert_eq!(calls()[..2], [format!("tone {NOTE_ERROR} 500"), "protection".into()]);
}
/// Runs the power task of a board whose charger cannot cut the battery off. `voltages` are the readings, one after
/// the other; the last one stays. Returns the time when the remote turned off, if it did within a minute.
fn empty_battery(voltages: &[u16], change: impl FnOnce(&mut World)) -> Option<i64> {
    boot(None);
    world(|w| {
        w.shipping_supported = false;
        (w.voltage, w.voltages) = (3900, voltages.iter().copied().collect());
        change(w);
    });
    at_ms(60_000, || std::panic::panic_any(StillOn));
    let end = catch_unwind(AssertUnwindSafe(|| exec::block_on(power_management_task())));
    let error = end.unwrap_err();
    if error.is::<StillOn>() {
        return None;
    }
    assert!(error.is::<DeepSleep>());
    Some(now_ms())
}
struct StillOn;
const LOW: u16 = pm_board::MIN_BATTERY_VOLTAGE - 1;
#[test]
fn an_empty_battery_turns_a_board_without_cutoff_off_in_the_normal_way() {
    let _g = fake::start();
    let off = empty_battery(&[LOW], |_| {}).unwrap();
    assert!((5_000..10_000).contains(&off), "{off} ms");
    let steps_taken = calls();
    // It beeps, and then does what the power button does: vibrate, save, sleep.
    assert!(count(&format!("tone {NOTE_ERROR} 500")) >= 5 && count("charger_cutoff") == 0);
    let at = |name: &str| steps_taken.iter().position(|c| c == name).unwrap();
    assert!(at("vibrate") < at("display_off") && at("display_off") < at("settings_flush"));
    assert!(at("settings_flush") < at("charger_deinit"));
    assert!(fake::log::lines().iter().any(|l| l.contains("Battery empty: 2999 mV. Turning off.")));
    // The button can wake it again.
    assert!(fake::sleep::can_wake());
    // At the limit itself it stays on.
    assert_eq!(empty_battery(&[LOW + 1], |_| {}), None);
}
#[test]
fn a_low_reading_or_a_dip_keeps_the_remote_on() {
    let _g = fake::start();
    let ok = 3300;
    assert_eq!(empty_battery(&[LOW, ok], |_| {}), None);
    assert_eq!(empty_battery(&[2500, ok], |_| {}), None);
    // Up to four low readings in a row, again and again.
    let dips: Vec<u16> = [LOW, LOW, 2600, LOW, ok].repeat(20);
    assert_eq!(empty_battery(&dips, |_| {}), None);
    // Failed readings say nothing. They neither turn the remote off nor hide an empty battery.
    assert_eq!(empty_battery(&[0], |_| {}), None);
    assert!(empty_battery(&[LOW, 0, LOW, 0, LOW, 0, LOW, LOW, LOW], |_| {}).is_some());
}
#[test]
fn an_empty_battery_with_a_cable_keeps_the_remote_on() {
    let _g = fake::start();
    assert_eq!(empty_battery(&[LOW], |w| w.powered = true), None);
    assert_eq!(count("tone"), 0);
    // The boards without a charger chip do not know that they charge, but they see a computer.
    assert_eq!(empty_battery(&[LOW], |w| w.usb_host = true), None);
    let off = empty_battery(&[LOW], |w| {
        w.usb_host = true;
        at_ms(20_000, || world(|w| w.usb_host = false));
    });
    assert!((25_000..30_000).contains(&off.unwrap()), "{off:?}");
}
#[test]
fn an_empty_battery_does_not_turn_the_remote_off_under_a_rider() {
    use pm_core::telemetry_types::BoardState;
    let _g = fake::start();
    for state in [
        BoardState::Running,
        BoardState::RunningTiltback,
        BoardState::RunningWheelslip,
        BoardState::RunningUpsidedown,
        BoardState::RunningFlywheel,
    ] {
        assert_eq!(empty_battery(&[LOW], |w| w.board_state = state as i32), None, "{state:?}");
        assert!(count(&format!("tone {NOTE_ERROR} 500")) > 50); // But it warns.
    }
    // It turns off when the ride ends.
    fn stop() {
        world(|w| w.board_state = BoardState::Startup as i32);
    }
    let off = empty_battery(&[LOW], |w| {
        w.board_state = BoardState::Running as i32;
        at_ms(20_000, stop);
    });
    assert!((20_000..23_500).contains(&off.unwrap()), "{off:?}");
}
/// The charger chip of these boards cuts the battery off, at the first low reading.
#[test]
fn boards_with_cutoff_keep_their_way_to_turn_off() {
    let _g = fake::start();
    assert_eq!(empty_battery(&[LOW], |w| w.shipping_supported = true), None);
    assert!(count("protection") > 50 && count("vibrate") == 0);
}
#[test]
fn start_up_binds_the_power_button_after_its_release() {
    let _g = fake::start();
    let bind_up = format!("bind {:?}", ButtonEvent::Up);
    let unbind_up = format!("unbind {:?}", ButtonEvent::Up);
    for held in [true, false] {
        boot(Some(PMU));
        fake::gpio::drive(BUTTON, !held);
        exec::block_on(power_management_init(&wdt()));
        assert_eq!((count(&bind_up), count(&unbind_up)), if held { (1, 0) } else { (0, 1) });
    }
    // A rejected hold sleeps again, without a vibration.
    boot(Some(PMU));
    fake::sleep::set_wakeup(wakeup::EXT1, 1 << BUTTON);
    world(|w| w.sample = WakeButtonSample::Cancelled);
    assert_eq!(end_of(power_management_init(&wdt())), End::Slept);
    assert_eq!(count("vibrate"), 0);
}
