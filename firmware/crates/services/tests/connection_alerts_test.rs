//! The sounds and vibrations of the connection and of the board alarm, from the change of the state to the chips. The real tasks run.
use pm_board::{BUZZER_ENABLED, BUZZER_LEVEL, HAPTIC_ENABLED};
use pm_control::{
    connection::{self, ConnectionState::*, *},
    events::{ControlEvents, control_set_listener},
    lock,
    stats::{self, stats_publish_board},
};
use pm_core::{protocol::lock::*, telemetry_types::BoardTelemetry};
use pm_hal::{
    fake::{self, exec, pwm::Op},
    time::now_ms,
};
use pm_services::{buzzer::*, haptic::*, powermanagement, vehicle_state::*};
use pm_settings::{
    state::{SettingsSnapshot, settings_set_connection_alerts, settings_set_haptics, settings_state_init},
    types::{ConnectionAlerts, Haptics},
};

const DRV_ADDR: u8 = 0x5A;
const BUZZER_ON: u32 = 511;
const BUZZER_OFF: u32 = if BUZZER_LEVEL != 0 { 0 } else { 1023 };
/// The notes in Hz, and the effect of the vibration chip.
type Heard = (Vec<u32>, Vec<u8>);

struct Remote {
    _guard: fake::Guard,
    ops: usize,
    writes: usize,
}
impl Remote {
    /// Just started, with the setting on.
    fn new() -> Self {
        let guard = fake::start();
        connection::fake::reset();
        stats::reset();
        lock::fake::reset();
        pm_services::buzzer::fake::reset();
        powermanagement::fake::reset(powermanagement::fake::real_deps());
        settings_state_init(&SettingsSnapshot::ZERO);
        settings_set_connection_alerts(ConnectionAlerts::On);
        control_set_listener(ControlEvents {
            activity: || (),
            pairing: |_| (),
            connection: vehicle_monitor_wake,
            inputs_changed: || (),
        });
        fake::i2c::attach(
            DRV_ADDR,
            Box::new(|_, read| {
                read.fill(0xE0);
                Ok(())
            }),
        );
        exec::spawn(buzzer_task());
        exec::spawn(haptic_task());
        exec::block_on(haptic_init());
        buzzer_init();
        exec::spawn(vehicle_monitor_task());
        let mut remote = Remote { _guard: guard, ops: 0, writes: 0 };
        remote.heard(10);
        remote
    }
    /// What was played since the last call and in the next `ms`.
    fn heard(&mut self, ms: u64) -> Heard {
        exec::run_for_ms(ms);
        let ops = fake::pwm::ops();
        let mut hz = 0;
        let mut notes = Vec::new();
        for (i, op) in ops.iter().enumerate() {
            match *op {
                Op::Timer { timer: 1, freq_hz, .. } => hz = freq_hz,
                Op::Duty { channel: 1, duty: BUZZER_ON } if i >= self.ops => notes.push(hz),
                _ => {}
            }
        }
        let writes = fake::i2c::writes();
        let new = writes[self.writes..].iter();
        let effects = new.filter(|(address, w)| *address == DRV_ADDR && w[0] == 0x04).map(|(_, w)| w[1]).collect();
        (self.ops, self.writes) = (ops.len(), writes.len());
        (notes, effects)
    }
    fn change(&mut self, state: ConnectionState) -> Heard {
        connection_update_state(state);
        self.heard(2000)
    }
}
fn nothing() -> Heard {
    (vec![], vec![])
}
/// On this board.
fn fitted(notes: &[u32], effect: u8) -> Heard {
    (if BUZZER_ENABLED { notes.into() } else { vec![] }, if HAPTIC_ENABLED { vec![effect] } else { vec![] })
}
fn connected() -> Heard {
    fitted(&[1047, 1568], 10)
}
fn reconnecting() -> Heard {
    fitted(&[880, 880], 7)
}
fn disconnected() -> Heard {
    fitted(&[1568, 1047], 14)
}
fn publish_duty(duty_cycle: u8) {
    stats_publish_board(&BoardTelemetry { duty_cycle, ..Default::default() }, 0);
}

#[test]
fn each_change_of_an_established_link_is_heard_once() {
    let mut remote = Remote::new();
    settings_set_haptics(Haptics::Off); // Another setting
    assert_eq!(remote.heard(5000), nothing(), "boot");
    assert_eq!(remote.change(Connecting), nothing());
    assert_eq!(remote.change(Connected), connected());
    assert_eq!(remote.heard(60_000), nothing());
    assert_eq!(remote.change(Reconnecting), reconnecting());
    assert_eq!(remote.change(Connected), connected());
    assert_eq!(remote.change(Reconnecting), reconnecting());
    assert_eq!(remote.change(Disconnected), disconnected());
    assert_eq!(remote.change(Connecting), nothing());
    assert_eq!(remote.change(Connected), connected());
    assert_eq!(remote.change(Disconnected), disconnected());
}

#[test]
fn failed_tries_are_silent() {
    let mut remote = Remote::new();
    for _ in 0..5 {
        assert_eq!((remote.change(Connecting), remote.change(Disconnected)), (nothing(), nothing()));
    }
    // A new call to the same board does not count as a loss, only its failure does.
    assert_eq!(remote.change(Connected), connected());
    assert_eq!(remote.change(Connecting), nothing());
    assert_eq!(remote.change(Disconnected), disconnected());
}

#[test]
fn it_starts_at_once_and_ends_soon() {
    for state in [Connected, Reconnecting, Disconnected] {
        let mut remote = Remote::new();
        if state == Disconnected {
            remote.change(Connected);
        }
        let start = now_ms();
        connection_update_state(state);
        exec::run_until_idle();
        assert_eq!(buzzer_is_busy(), BUZZER_ENABLED);
        while buzzer_is_busy() {
            exec::run_for_ms(1);
        }
        if BUZZER_ENABLED {
            assert!((150..=400).contains(&(now_ms() - start)), "{state:?}: {} ms", now_ms() - start);
            assert_eq!(fake::pwm::duty(1), Some(BUZZER_OFF));
        }
    }
}

#[test]
fn a_flapping_link_does_not_rattle() {
    let mut remote = Remote::new();
    assert_eq!(remote.change(Connected), connected());
    // Back before the next alert is due: only the first change is heard, then how it ended.
    connection_update_state(Reconnecting);
    assert_eq!(remote.heard(300), reconnecting());
    for state in [Connected, Reconnecting, Connected, Reconnecting, Connected] {
        connection_update_state(state);
        assert_eq!(remote.heard(200), nothing());
    }
    assert_eq!(remote.heard(3000), connected());
    connection_update_state(Reconnecting);
    assert_eq!(remote.heard(300), reconnecting());
    connection_update_state(Connected);
    assert_eq!(remote.heard(300), nothing());
    connection_update_state(Reconnecting);
    assert_eq!(remote.heard(5000), nothing(), "nothing new");

    let mut count = 0;
    for i in 0..100 {
        connection_update_state(if i % 2 == 0 { Connected } else { Reconnecting });
        let (notes, effects) = remote.heard(100);
        count += notes.len() / 2;
        assert!(effects.len() <= 1);
    }
    assert!(count <= 7, "{count} in 10 s");
    connection_update_state(Disconnected);
    exec::run_for_ms(3000);
    let (notes, effects) = remote.heard(0);
    let (last_notes, last_effect) = disconnected();
    assert!(notes.ends_with(&last_notes) && effects.ends_with(&last_effect));
}

#[test]
fn off_is_silent_and_on_tells_only_what_is_new() {
    let mut remote = Remote::new();
    settings_set_connection_alerts(ConnectionAlerts::Off);
    for state in [Connected, Reconnecting, Disconnected, Connected] {
        assert_eq!(remote.change(state), nothing());
    }
    settings_set_connection_alerts(ConnectionAlerts::On);
    assert_eq!(remote.heard(3000), nothing());
    assert_eq!(remote.change(Reconnecting), reconnecting());
}

#[test]
fn a_riding_alert_wins() {
    let mut remote = Remote::new();
    assert_eq!(remote.change(Connected), connected());
    let critical = || fitted(&[523], 16);
    // Both at the same moment.
    publish_duty(95);
    connection_update_state(Reconnecting);
    assert_eq!(remote.heard(990), critical());
    assert_eq!(remote.heard(1000), reconnecting(), "after the end of the riding alert, which goes on");
    // The end of the danger, and the news in the same moment: the stop does not cut it off.
    assert_eq!(remote.heard(2000), nothing());
    assert_eq!(remote.change(Disconnected), disconnected());
    assert_eq!(remote.change(Connected), connected());

    // The riding alert comes during the other one. Its tone has the right pitch.
    connection_update_state(Reconnecting);
    assert_eq!(remote.heard(30), fitted(&[880], 7));
    publish_duty(95);
    vehicle_monitor_wake(); // Or it looks within 100 ms.
    assert_eq!(remote.heard(1500), critical());
}

#[test]
fn another_sound_ends_first() {
    let mut remote = Remote::new();
    buzzer_set_tone(600, 500);
    connection_update_state(Connected);
    if BUZZER_ENABLED {
        assert_eq!(remote.heard(450), (vec![600], vec![]));
    }
    assert_eq!(remote.heard(500), connected());
}

/// The warning of an empty battery, or the music of a game.
#[test]
fn a_sound_without_end_only_leaves_the_vibration() {
    let mut remote = Remote::new();
    buzzer_play_sequence(&[BuzzerNote { frequency: 600, duration_ms: 500 }], true);
    connection_update_state(Connected);
    let (notes, effects) = remote.heard(1200);
    if BUZZER_ENABLED {
        assert!(notes.iter().all(|hz| *hz == 600) && buzzer_sequence_playing());
    }
    assert_eq!(effects, connected().1);
    buzzer_stop();
    assert_eq!(remote.heard(3000), nothing(), "not again");
    assert_eq!(remote.change(Reconnecting), reconnecting());
}

#[test]
fn turning_off_is_silent() {
    let mut remote = Remote::new();
    assert_eq!(remote.change(Connected), connected());
    connection_update_state(Reconnecting);
    exec::run_for_ms(30); // In the middle of the sound.
    powermanagement::enter_sleep();
    connection_update_state(Disconnected);
    exec::block_on(buzzer_deinit());
    let _ = remote.heard(0);
    assert_eq!(remote.heard(5000), nothing());
    if BUZZER_ENABLED {
        assert_eq!(fake::pwm::duty(1), Some(BUZZER_OFF));
    }
}

#[test]
fn the_alarm_of_the_board_rings_until_the_user_reacts() {
    let mut remote = Remote::new();
    let alarm = || fitted(&[1047, 880, 1047, 880], 15);
    let mut says = |state, ms| {
        lock::fake::answer(state);
        remote.heard(ms)
    };
    assert_eq!(says(LOCKED, 3000), nothing());
    let warning = if HAPTIC_ENABLED { vec![12] } else { vec![] };
    assert_eq!(says(MOVED, 3000), (vec![], warning));
    for _ in 0..3 {
        assert_eq!(says(ALARM, 1500), alarm());
    }
    lock::lock_close_page();
    assert_eq!(says(ALARM, 5000), nothing());
    assert_eq!(says(LOCKED, 5000), nothing());
    assert_eq!(says(ALARM, 1500), alarm());
    assert_eq!(says(LOCKED, 5000), nothing());

    settings_set_haptics(Haptics::Off);
    assert_eq!(says(ALARM, 1500), (alarm().0, vec![]));
    settings_set_haptics(Haptics::On);
    settings_set_connection_alerts(ConnectionAlerts::Off);
    assert_eq!(says(ALARM, 1500), (vec![], alarm().1));
}
