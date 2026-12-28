//! Ports of `tests/early_wake_test.cpp`, `charger_wake_test.cpp`,
//! `wake_sources_test.cpp`, `test_shipping_mode.py` and the last part of
//! `wake_hold_test.cpp`. The real functions run; the other modules are
//! replaced through `powermanagement::fake`.
use pm_app::{
    charge::{charge_driver::RemotePowerState, sy6970::sy6970_probe_wake_power},
    modules::{settings_types::*, stats::RemoteStats, telemetry_types::RemoteChargeState},
    remote::{
        powermanagement::*,
        remoteinputs::ButtonEvent,
        tones::{NOTE_ERROR, NOTE_SUCCESS},
        wake_button_sampler::WakeButtonSample,
    },
};
use pm_hal::{
    EspErr, Mode, Pull, Retained,
    fake::{self, exec},
    gpio,
    sleep::{self, DeepSleep},
    system::Restarted,
    task::Wdt,
    wakeup,
};
use std::{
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
    sample: WakeButtonSample,
    shipping_supported: bool,
    cutoff: Result<(), EspErr>,
    cutoff_removes_power: bool,
    voltage: u16,
    board_state: i32,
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
        connection_update_state: |_| call("disconnect"),
        display_off: || later(|| call("display_off")),
        enter_protection_mode: || later(|| call("protection")),
        get_power_state: || {
            later(|| {
                call("power");
                world(|w| RemotePowerState {
                    voltage: w.voltage,
                    charge_state: RemoteChargeState::NotCharging,
                    current: 0,
                    is_powered: w.powered,
                    is_fault: false,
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
        stats_snapshot: || world(|w| stats(w.voltage, w.board_state)),
        stats_update: || {},
        unregister_primary_button_cb: |event| call(format!("unbind {event:?}")),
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
        sample: WakeButtonSample::Unavailable,
        shipping_supported: true,
        cutoff: Ok(()),
        cutoff_removes_power: true,
        voltage: 3900,
        board_state: 0,
        saves_hang: false,
        calls: Vec::new(),
    });
    pm_app::remote::powermanagement::fake::reset(deps(pmu_int));
    fake::gpio::drive(BUTTON, true);
    fake::gpio::drive(PMU, true);
    acc1_power_set_level(true);
}
use pm_app::remote::powermanagement::fake as steps;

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

// ---- early_wake_test.cpp ----

#[test]
fn wake_probe_only_reads_the_status_and_fault_registers() {
    let _g = fake::start();
    pm_app::remote::i2c::init_i2c();
    static BUS: Mutex<(u8, bool, Vec<u8>)> = Mutex::new((4, true, Vec::new()));
    fake::i2c::attach(
        0x6a,
        Box::new(|write, read| {
            // No configuration or write is allowed here.
            assert!(write.len() == 1 && read.len() == 1 && fake::i2c::timeout_ms() == 20);
            assert!(write[0] == 0x0b || write[0] == 0x0c);
            let mut bus = BUS.lock().unwrap();
            bus.2.push(write[0]);
            if !bus.1 {
                return Err(EspErr::FAIL);
            }
            read[0] = if write[0] == 0x0b { bus.0 } else { 0 };
            Ok(())
        }),
    );
    assert_eq!(exec::block_on(sy6970_probe_wake_power()), Some(true));
    assert_eq!(BUS.lock().unwrap().2, [0x0b, 0x0c, 0x0c]);
    BUS.lock().unwrap().0 = 0;
    assert_eq!(exec::block_on(sy6970_probe_wake_power()), Some(false));
    BUS.lock().unwrap().1 = false;
    assert_eq!(exec::block_on(sy6970_probe_wake_power()), None);
}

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

    // Not in the C test: nothing but the probe ran, and the wake is armed again.
    assert!(early(ext1, button, true, true, Cancelled));
    assert_eq!(calls(), ["probe"]);
    assert_eq!(fake::ulp::armed().unwrap().gpio, BUTTON);
    let ops = fake::sleep::ops();
    assert_eq!(ops[ops.len() - 2..], [fake::sleep::Op::Ext1(button | pmu, false), fake::sleep::Op::DeepSleep]);
}

// ---- charger_wake_test.cpp ----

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
    assert_eq!(pm_hal::time::now_ms(), 200);
    assert!(fake::log::lines()[0].contains("PMU_INT did not go high within the expected time."));
}

// ---- wake_sources_test.cpp, built there with and without PMU_INT ----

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
/// Not in the C tests: every control pin is driven to its off level and held.
#[test]
fn control_pins_are_held_during_sleep_and_released_at_boot() {
    let _g = fake::start();
    boot(Some(PMU));
    steps::configure_sleep_pins();
    let pins = [
        (pm_board::DISP_BL, false),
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

// ---- test_shipping_mode.py ----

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
/// Only in the Rust version: here a save may still wait when the remote turns off.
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

// ---- wake_hold_test.cpp, last part ----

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

// ---- Not in the C tests: the power task and the start-up ----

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
    assert!(
        lines.iter().any(|l| l.contains("W (10200) PUBREMOTE-POWERMANAGEMENT: Button held for 10 s.")),
        "{lines:?}"
    );
    assert_eq!(count("vibrate"), 1);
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
    assert!(fake::log::lines()[0].starts_with("I (5050) PUBREMOTE-POWERMANAGEMENT: Shutdown initiated."));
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
