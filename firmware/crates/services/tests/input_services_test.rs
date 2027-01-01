//! The haptic, buzzer, LED and IMU tasks on fake hardware. A board without a part only
//! checks that nothing happens.
use pm_board::{
    BUZZER_ENABLED, BUZZER_LEVEL, BUZZER_PWM, HAPTIC_EN, HAPTIC_ENABLED, IMU_ENABLED, LED_COUNT, LED_DATA, LED_ENABLED,
    QMI8658_ADDR,
};
use pm_control::stats::stats_publish_board;
use pm_core::led::Led;
use pm_core::{
    haptic::HapticFeedbackPattern,
    imu::types::{ImuData, ImuEvent},
    telemetry_types::BoardTelemetry,
};
use pm_hal::{EspErr, fake, fake::exec, fake::pwm::Op, time};
use pm_services::{buzzer::*, haptic::*, imu::*, led::*, startup::startup_cb, vehicle_state::*};
use pm_settings::{
    state::{settings_set_haptics, settings_set_led_mode, settings_set_startup_sound, settings_set_theme_color},
    types::{Haptics, ImuCalibrationSettings, LedMode, StartupSound},
};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU32, Ordering::SeqCst},
};

const DRV_ADDR: u8 = 0x5A;

/// Counts what the driver did, from the bus and the log.
#[derive(Debug, PartialEq, Default)]
struct HapticCalls {
    init: usize,
    play: usize,
    stop: usize,
    deinit: usize,
}
fn haptic_calls() -> HapticCalls {
    let lines = fake::log::lines();
    let count = |text: &str| lines.iter().filter(|l| l.contains(text)).count();
    HapticCalls {
        init: count("PUBMOTE-HAPTIC: Initializing DRV2605"),
        play: count("PUBMOTE-HAPTIC: Playing vibration"),
        stop: count("PUBMOTE-HAPTIC: Stopping vibration"),
        deinit: count("PUBMOTE-HAPTIC: Deinitializing DRV2605"),
    }
}
#[test]
fn haptic_lifecycle() {
    let _g = fake::start();
    if !HAPTIC_ENABLED {
        exec::block_on(haptic_init());
        haptic_vibrate(HapticFeedbackPattern::Alert750ms);
        exec::block_on(haptic_deinit());
        return assert_eq!(haptic_calls(), HapticCalls::default());
    }
    let works = Arc::new(AtomicBool::new(true));
    let answers = works.clone();
    fake::i2c::attach(
        DRV_ADDR,
        Box::new(move |_, read| {
            read.fill(0xE0);
            if answers.load(SeqCst) { Ok(()) } else { Err(EspErr::INVALID_RESPONSE) }
        }),
    );
    exec::spawn(haptic_task());

    haptic_vibrate(HapticFeedbackPattern::Alert750ms);
    haptic_stop_vibration();
    exec::block_on(haptic_deinit());
    exec::run_until_idle();
    assert_eq!(haptic_calls(), HapticCalls::default());
    assert_eq!(time::now_ms(), 0);

    exec::block_on(haptic_init());
    exec::block_on(haptic_init());
    startup_cb();
    exec::run_until_idle();
    assert!(fake::i2c::writes().contains(&(DRV_ADDR, vec![0x04, 15])));
    let before_end = time::now_ms();
    exec::block_on(haptic_deinit());
    exec::block_on(haptic_deinit());
    assert_eq!(haptic_calls(), HapticCalls { init: 1, play: 1, stop: 1, deinit: 1 });
    // 10 ms after the stop, and 10 ms in the driver.
    assert_eq!(time::now_ms() - before_end, 20);
    assert!(!fake::gpio::pin(HAPTIC_EN.unwrap()).level);

    works.store(false, SeqCst);
    exec::block_on(haptic_init());
    startup_cb();
    haptic_vibrate(HapticFeedbackPattern::Alert750ms);
    exec::block_on(haptic_deinit());
    exec::run_for_ms(100);
    assert_eq!(haptic_calls(), HapticCalls { init: 2, play: 1, stop: 1, deinit: 1 });
}

/// Starts the vibration. The closure gives the effects that the chip has played since the last call.
fn start_haptics() -> impl FnMut() -> Vec<u8> {
    fake::i2c::attach(
        DRV_ADDR,
        Box::new(|_, read| {
            read.fill(0xE0);
            Ok(())
        }),
    );
    exec::spawn(haptic_task());
    let mut seen = 0;
    let mut played = move || {
        exec::run_until_idle();
        let writes = fake::i2c::writes();
        let new = &writes[core::mem::replace(&mut seen, writes.len())..];
        new.iter().filter(|(address, w)| *address == DRV_ADDR && w[0] == 0x04).map(|(_, w)| w[1]).collect()
    };
    haptic_tap(HapticFeedbackPattern::SingleClick); // Too early
    exec::block_on(haptic_init());
    let _: Vec<u8> = played(); // The start itself writes the register too.
    played
}
#[test]
fn an_alert_beats_a_tap_and_a_tap_beats_a_tick() {
    use HapticFeedbackPattern::*;
    let _g = fake::start();
    let mut played = start_haptics();
    let lines = fake::log::lines().len();
    haptic_tap(SingleClick);
    if !HAPTIC_ENABLED {
        haptic_tick();
        haptic_alert(Alert1000ms);
        return assert_eq!(played(), []);
    }
    assert_eq!(played(), [1]);
    haptic_tap(SingleClick);
    assert_eq!(played(), [1], "a tap does not hold up the next one");
    haptic_tick();
    assert_eq!(played(), [], "the click still runs");
    exec::run_for_ms(100);
    haptic_tick();
    assert_eq!(played(), [26]);
    haptic_tick();
    assert_eq!(played(), [], "dropped, not queued");
    haptic_tap(SingleClick);
    assert_eq!(played(), [1], "a tick does not hold up a tap");
    exec::run_for_ms(100);
    haptic_tick();
    haptic_tap(SingleClick);
    haptic_tick();
    assert_eq!(played(), [1], "both at the same moment");
    assert_eq!(fake::log::lines().len(), lines, "neither is in the log");

    for (pattern, effect, length_ms) in [(SoftBuzz, 13, 300), (Alert750ms, 15, 750), (Alert1000ms, 16, 1000)] {
        // Asked for at the same moment, in both orders.
        haptic_tap(SingleClick);
        haptic_alert(pattern);
        haptic_tap(SingleClick);
        haptic_tick();
        assert_eq!(played(), [effect]);
        exec::run_for_ms(length_ms - 10);
        haptic_tap(SingleClick);
        haptic_tick();
        assert_eq!(played(), [], "{pattern:?} still runs");
        exec::run_for_ms(10);
        haptic_tap(SingleClick);
        assert_eq!(played(), [1], "{pattern:?} has ended");
    }
    // A worse alert replaces the one before. The end of the danger lets taps through at once.
    haptic_alert(SoftBuzz);
    assert_eq!(played(), [13]);
    haptic_alert(Alert1000ms);
    assert_eq!(played(), [16]);
    haptic_stop_vibration();
    played();
    haptic_tap(SingleClick);
    assert_eq!(played(), [1]);
    // The vibration of an action takes the place of the click that started it.
    haptic_tap(SingleClick);
    haptic_vibrate(DoubleClick);
    assert_eq!(played(), [10]);
    exec::block_on(haptic_deinit());
}
#[test]
fn off_leaves_only_alerts() {
    use HapticFeedbackPattern::*;
    if !HAPTIC_ENABLED {
        return;
    }
    let _g = fake::start();
    let mut played = start_haptics();
    settings_set_haptics(Haptics::Off);
    startup_cb();
    assert_eq!(played(), []);
    for (setting, others) in [(Haptics::Off, false), (Haptics::On, true)] {
        settings_set_haptics(setting);
        let calls: [(fn(), u8); 3] =
            [(|| haptic_tap(SingleClick), 1), (haptic_tick, 26), (|| haptic_vibrate(Alert750ms), 15)];
        for (call, effect) in calls {
            call();
            assert_eq!(played(), if others { vec![effect] } else { vec![] }, "{setting:?}");
            exec::run_for_ms(1000);
        }
        haptic_alert(Alert1000ms);
        assert_eq!(played(), [16]);
        exec::run_for_ms(1000);
    }
    exec::block_on(haptic_deinit());
}

const BUZZER_ON: u32 = 511;
const BUZZER_OFF: u32 = if BUZZER_LEVEL != 0 { 0 } else { 1023 };
fn buzzer_duty() -> u32 {
    fake::pwm::duty(1).unwrap()
}
#[test]
fn buzzer_plays_from_init_to_deinit() {
    let _g = fake::start();
    pm_services::buzzer::fake::reset();
    if !BUZZER_ENABLED {
        buzzer_init();
        buzzer_set_tone(523, 100);
        exec::block_on(buzzer_deinit());
        return assert!(fake::pwm::ops().is_empty());
    }
    settings_set_startup_sound(StartupSound::Beep);
    exec::spawn(buzzer_task());
    exec::run_for_ms(100);
    assert!(fake::pwm::ops().is_empty());

    buzzer_init();
    let pin = BUZZER_PWM.unwrap();
    assert_eq!(fake::pwm::ops(), [Op::Channel { channel: 1, timer: 1, pin, duty: BUZZER_OFF, invert: false }]);
    exec::run_for_ms(20);
    startup_cb();
    exec::run_for_ms(50);
    assert!(fake::pwm::ops().contains(&Op::Timer { timer: 1, freq_hz: 523, bits: 10 }));
    assert_eq!(buzzer_duty(), BUZZER_ON);
    exec::run_for_ms(440);
    assert_eq!(buzzer_duty(), BUZZER_ON);
    exec::run_for_ms(100);
    assert_eq!(buzzer_duty(), BUZZER_OFF);

    // The buzzer keeps a copy of the notes, and the first one starts at once.
    let mut notes = vec![BuzzerNote { frequency: 1000, duration_ms: 100 }];
    buzzer_play_sequence(&notes, true);
    notes[0].frequency = 0;
    assert!(buzzer_sequence_playing());
    assert_eq!(buzzer_duty(), BUZZER_ON);
    exec::run_for_ms(1000);
    assert!(buzzer_sequence_playing());
    assert_eq!(
        fake::pwm::ops().iter().rev().find(|op| matches!(op, Op::Timer { .. })).copied(),
        Some(Op::Timer { timer: 1, freq_hz: 1000, bits: 10 })
    );

    exec::block_on(buzzer_deinit());
    assert!(!buzzer_sequence_playing());
    assert_eq!(buzzer_duty(), BUZZER_OFF);
    let ops = fake::pwm::ops().len();
    buzzer_set_tone(800, 100);
    exec::run_for_ms(500);
    assert_eq!(fake::pwm::ops().len(), ops);
    buzzer_stop();
    // 0 and no time are refused.
    buzzer_set_tone(0, 100);
    assert!(fake::log::lines().iter().any(|l| l.contains("Invalid frequency or duration for buzzer tone")));
}

/// Red, green and blue of the last frame.
fn color() -> [u8; 3] {
    let frames = fake::led_strip::take_frames();
    let (_, leds) = frames.last().expect("no frame");
    assert_eq!(leds.len(), LED_COUNT as usize);
    assert!(leds.iter().all(|l| *l == leds[0]));
    let [g, r, b] = leds[0];
    [r, g, b]
}
#[test]
fn led_frames_startup_and_end() {
    let _g = fake::start();
    if !LED_ENABLED {
        exec::spawn(led_task());
        exec::block_on(led_init());
        led_set_alert(0xFF0000);
        exec::run_for_ms(100);
        exec::block_on(led_deinit());
        return assert!(fake::led_strip::take_frames().is_empty());
    }
    settings_set_led_mode(LedMode::Solid);
    settings_set_theme_color(0x0000FF);
    exec::spawn(led_task());
    exec::run_for_ms(50);
    exec::block_on(led_init());
    assert_eq!(fake::led_strip::pin(), LED_DATA);
    exec::run_for_ms(1);
    let begin = time::now_us();
    startup_cb();
    exec::run_for_ms(1000);
    let frames = fake::led_strip::take_frames();
    // One every 10 ms: the pause starts after the frame, and ends at a full tick.
    assert_eq!(frames.windows(2).filter(|w| w[1].0 - w[0].0 == 10_000).count(), frames.len() - 1);
    assert!(frames.len() >= 99);
    // The pulse goes up and down.
    let blue: Vec<u8> = frames.iter().map(|f| f.1[0][2]).collect();
    assert!(blue.iter().max() == Some(&255) && blue.last() < Some(&255), "{blue:?}");
    // The startup effect ends after 3 s. Then the theme colour stays.
    exec::run_for_us((begin + 3_300_000 - time::now_us()) as u64);
    let frames = fake::led_strip::take_frames();
    assert!(frames[frames.len() - 10..].iter().all(|f| f.1[0] == [0, 0, 255]));

    led_set_alert(0xFF0000);
    exec::run_for_ms(300);
    assert_eq!(color(), [255, 0, 0]);
    led_clear_alert();
    exec::run_for_ms(300);
    assert_eq!(color(), [0, 0, 255]);

    exec::run_for_us(3); // In the middle of the pause.
    exec::block_on(led_deinit());
    assert_eq!(color(), [0, 0, 0]);
    assert_eq!(fake::led_strip::pin(), None);
    exec::run_for_ms(100);
    assert!(fake::led_strip::take_frames().is_empty());
    assert!(fake::log::lines().last().unwrap().contains("LED strip deinitialized"));
}
#[test]
fn charging_led_override_and_restoration() {
    let _g = fake::start();
    if !LED_ENABLED {
        return;
    }
    settings_set_led_mode(LedMode::Solid);
    settings_set_theme_color(0x0000FF);
    exec::spawn(led_task());
    exec::block_on(led_init());
    let color_at_ms = |ms: i64| {
        exec::run_for_us((ms * 1000 - time::now_us()) as u64);
        color()
    };
    led_set_effect_solid(0x0000FF);
    led_set_effect_charging(LedChargingState::Active);
    let [peak, g, b] = color_at_ms(1005);
    assert!(peak > g && g > 0 && b == 0);
    let [r, ..] = color_at_ms(2005);
    assert!(r < peak && r > 0);

    led_set_effect_charging(LedChargingState::Complete);
    let [r, g, b] = color_at_ms(2100);
    assert!(g > r && g > b);
    // A late startup callback or alert updates the underlying effect only.
    led_apply_mode();
    led_set_alert(0xFF0000);
    let [r, g, _] = color_at_ms(2200);
    assert!(g > r);
    led_set_effect_charging(LedChargingState::None);
    assert_eq!(color_at_ms(2520), [255, 0, 0]);

    led_set_effect_charging(LedChargingState::Powered);
    let [r, g, b] = color_at_ms(2600);
    assert!(r > g && g > 0 && b == 0);
    settings_set_led_mode(LedMode::Off);
    for (i, state) in
        [LedChargingState::Active, LedChargingState::Complete, LedChargingState::Powered].into_iter().enumerate()
    {
        led_set_effect_charging(state);
        assert_eq!(color_at_ms(2700 + 100 * i as i64), [0, 0, 0]);
    }
    led_set_effect_charging(LedChargingState::None);
    led_clear_alert();
    exec::block_on(led_deinit());
}

/// A QMI8658 that finishes every command at once.
fn attach_imu(regs: Arc<Mutex<[u8; 256]>>, reads: Arc<AtomicU32>) {
    let device = move |write: &[u8], read: &mut [u8]| {
        let mut regs = regs.lock().unwrap();
        let reg = write[0] as usize;
        if let Some(value) = write.get(1) {
            regs[reg] = *value;
            match reg {
                0x0A => regs[0x2D] = if *value != 0 { 0x80 } else { 0 },
                0x60 => regs[0x4D] = 0x80,
                _ => {}
            }
        }
        reads.fetch_add((reg == 0x35) as u32, SeqCst);
        read.copy_from_slice(&regs[reg..][..read.len()]);
        Ok(())
    };
    fake::i2c::attach(QMI8658_ADDR as u8, Box::new(device));
}
static GESTURES: Mutex<Vec<ImuGesture>> = Mutex::new(Vec::new());
fn on_gesture(gesture: ImuGesture) {
    GESTURES.lock().unwrap().push(gesture);
}
#[test]
fn imu_samples_from_init_to_deinit() {
    let _g = fake::start();
    if !IMU_ENABLED {
        exec::block_on(imu_init());
        assert!(!imu_driver_is_initialized() && imu_latest_data().is_none());
        assert_eq!(imu_register_gesture_callback(on_gesture), Err(EspErr::NOT_SUPPORTED));
        return exec::block_on(imu_deinit());
    }
    let regs = Arc::new(Mutex::new([0u8; 256]));
    let reads = Arc::new(AtomicU32::new(0));
    exec::spawn(imu_task());

    // The sensor does not answer at boot. The task runs all the same.
    exec::block_on(imu_init());
    exec::run_for_ms(200);
    assert!(!imu_driver_is_initialized());
    assert!(!imu_latest_data().unwrap().accel_valid);

    {
        let mut regs = regs.lock().unwrap();
        (regs[0x00], regs[0x02]) = (0x05, 0x20);
        regs[0x35 + 4..0x35 + 6].copy_from_slice(&8192i16.to_le_bytes()); // 1 g on Z
    }
    attach_imu(regs.clone(), reads.clone());
    imu_retry_init();
    exec::run_for_ms(3000);
    assert!(imu_driver_is_initialized());
    let data = imu_latest_data().unwrap();
    assert!(data.accel_valid && (data.accel_z.abs() - 1.0).abs() < 1e-3, "{data:?}");
    imu_retry_init(); // Does nothing now.

    imu_register_gesture_callback(on_gesture).unwrap();
    imu_register_gesture_callback(on_gesture).unwrap(); // Only once in the list.
    let before = reads.load(SeqCst);
    exec::run_for_ms(1000);
    assert_eq!(reads.load(SeqCst) - before, 20);
    let poses = std::mem::take(&mut *GESTURES.lock().unwrap());
    assert_eq!(poses.len(), 20, "{poses:?}");

    (regs.lock().unwrap()[0x2F], regs.lock().unwrap()[0x59]) = (0x02, 2);
    exec::run_for_ms(50);
    assert_eq!(GESTURES.lock().unwrap()[0], ImuGesture::DoubleTap);
    imu_unregister_gesture_callback(on_gesture).unwrap();
    assert_eq!(imu_unregister_gesture_callback(on_gesture), Err(EspErr::NOT_FOUND));

    exec::block_on(imu_deinit());
    assert!(!imu_driver_is_initialized());
    let end = reads.load(SeqCst);
    exec::run_for_ms(500);
    assert_eq!(reads.load(SeqCst), end);
    imu_retry_init();
    exec::block_on(imu_deinit());
    assert!(fake::log::lines().iter().any(|l| l.contains("PUBMOTE-IMU: IMU task ended")));
}
#[test]
fn imu_calibration_order() {
    let data = ImuData {
        accel_x: 1.0,
        accel_y: 2.0,
        accel_z: 3.0,
        gyro_x: 4.0,
        gyro_y: 5.0,
        gyro_z: 6.0,
        event: ImuEvent::Tap,
        accel_valid: true,
        gyro_valid: true,
    };
    let calibration = ImuCalibrationSettings {
        accel_x_offset: 0.5,
        accel_y_offset: 0.25,
        accel_z_offset: 1.0,
        invert_x: true,
        invert_y: false,
        invert_z: true,
        swap_xy: true,
    };
    // Offsets are in the axes of the chip, inversion in those of the remote.
    let out = calibrate(data, &calibration);
    assert_eq!((out.accel_x, out.accel_y, out.accel_z), (-1.75, 0.5, -2.0));
    assert_eq!((out.gyro_x, out.gyro_y, out.gyro_z), (-5.0, 4.0, -6.0));
    // Without a reading nothing is changed.
    let invalid = ImuData { accel_valid: false, ..data };
    assert_eq!(calibrate(invalid, &calibration), invalid);
}

/// The LED values of a colour, after the transition at its start.
fn solid(color: u32) -> [u8; 3] {
    let mut led = Led::new();
    led.set_solid(color, -1_000_000);
    let shown = led.frame(0, false);
    [shown.r, shown.g, shown.b]
}
/// The real LED, buzzer and haptic tasks run here.
#[test]
fn vehicle_alerts() {
    use UtilizationStatus::{Caution, Critical, None as Normal, Warning};
    let _g = fake::start();
    settings_set_led_mode(LedMode::Solid);
    settings_set_theme_color(0x0000FF);
    fake::i2c::attach(
        DRV_ADDR,
        Box::new(|_, read| {
            read.fill(0xE0);
            Ok(())
        }),
    );
    exec::spawn(led_task());
    exec::spawn(buzzer_task());
    exec::spawn(haptic_task());
    exec::block_on(haptic_init());
    exec::block_on(led_init());
    buzzer_init();
    led_apply_mode();
    let publish = |duty_cycle, phase_utilization, battery_utilization| {
        let reading = BoardTelemetry { duty_cycle, phase_utilization, battery_utilization, ..Default::default() };
        stats_publish_board(&reading, 0);
    };
    let vibrations = || fake::log::lines().iter().filter(|l| l.contains("Vibrating with pattern")).count();
    let stops = || fake::log::lines().iter().filter(|l| l.contains("PUBMOTE-HAPTIC: Stopping vibration")).count();
    let tones = || fake::pwm::ops().iter().filter(|op| matches!(op, Op::Duty { channel: 1, duty: BUZZER_ON })).count();
    publish(69, 0, 0);
    exec::spawn(vehicle_monitor_task());
    exec::run_for_ms(300);

    // Current limits must trigger alerts even with duty below every threshold.
    // Duty, phase, battery; the status, and how often it vibrates and beeps until then.
    let steps = [
        (69, 0, 0, Normal, 0, 0),
        (20, 70, 0, Caution, 1, 0),
        (20, 80, 0, Warning, 2, 0),
        (20, 0, -90, Critical, 3, 1),
        (20, 0, -90, Critical, 3, 1),
        (20, 0, -80, Warning, 3, 1),
        (20, -69, 69, Normal, 3, 1),
        (90, 0, 0, Critical, 4, 2),
        (0, 0, 0, Normal, 4, 2),
    ];
    let mut clears = 0;
    let mut last = Normal;
    for (i, (duty, phase, battery, status, haptics, beeps)) in steps.into_iter().enumerate() {
        publish(duty, phase, battery);
        exec::run_for_ms(700);
        let shown = if status == Normal { 0x0000FF } else { get_utilization_color(status) };
        if LED_ENABLED {
            assert_eq!(color(), solid(shown), "step {i}");
        }
        clears += (status == Normal && last != Normal) as usize;
        last = status;
        if HAPTIC_ENABLED {
            // Each stop is logged twice: when it is asked for, and when the task does it.
            assert_eq!((vibrations(), stops()), (haptics, 2 * clears), "step {i}");
        }
        assert_eq!(tones(), if BUZZER_ENABLED { beeps } else { 0 }, "step {i}");
    }
    exec::block_on(haptic_deinit());
    exec::block_on(led_deinit());
    exec::block_on(buzzer_deinit());
}
