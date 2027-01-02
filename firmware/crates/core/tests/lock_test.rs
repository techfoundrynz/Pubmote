//! How the remote locks a board, and what it believes meanwhile.
use pm_core::{
    control::lock::{Lock, LockPage},
    protocol::lock::{
        Change::{StopAlarm, Unlock},
        *,
    },
};

const SECRET: u32 = 1234;
const UNLOCKED: u8 = 0;
/// A board that has answered request 1 at the time 0.
fn known(state: u8) -> Lock {
    let mut lock = Lock::new();
    assert_eq!(lock.next(0, SECRET), None); // Not before the first page.
    lock.page_opened();
    lock.toggle(); // Nothing to lock yet.
    assert_eq!(lock.next(0, SECRET), Some((1, None)));
    lock.received(1, state);
    assert_eq!((lock.state(), lock.changing()), (Some(state), false));
    lock
}
/// Everything that goes out up to `end`, in passes of 20 ms.
fn sent(lock: &mut Lock, from: i64, end: i64) -> Vec<(i64, u8, Option<Change>)> {
    let passes = (from..=end).step_by(20);
    passes.filter_map(|now| lock.next(now, SECRET).map(|(sequence, change)| (now, sequence, change))).collect()
}

#[test]
fn a_request_is_repeated_until_the_board_has_done_it() {
    for (before, after) in
        [(UNLOCKED, LOCKED), (LOCKED, UNLOCKED), (MOVED, UNLOCKED), (ALARM, UNLOCKED), (AFTER_ALARM, UNLOCKED)]
    {
        let mut lock = known(before);
        let on = Some(if after == LOCKED { Change::Lock } else { Unlock });
        lock.toggle();
        lock.toggle(); // A second press does not take it back.
        assert_eq!(sent(&mut lock, 20, 420), [(20, 2, on), (220, 2, on), (420, 2, on)]);
        lock.received(1, before); // Too late.
        assert_eq!((lock.state(), lock.changing()), (Some(before), true));
        lock.received(2, after);
        lock.received(2, after);
        assert_eq!((lock.state(), lock.changing(), lock.take_failed()), (Some(after), false, None));
        let next = if after == LOCKED { 1000 } else { 5000 };
        assert_eq!(sent(&mut lock, 440, next), [(next, 3, None)]);
    }
}
#[test]
fn an_answer_to_a_reading_does_not_end_a_change() {
    let mut lock = known(UNLOCKED);
    assert_eq!(lock.next(5000, SECRET), Some((2, None)));
    lock.toggle();
    lock.received(2, UNLOCKED);
    assert!(lock.changing());
    assert_eq!(lock.next(5020, SECRET), Some((3, Some(Change::Lock))));
}
#[test]
fn a_refusal_and_silence_are_reported_once() {
    let mut lock = known(RIDING);
    lock.toggle();
    assert_eq!(lock.next(20, SECRET), Some((2, Some(Change::Lock))));
    lock.received(2, RIDING);
    assert_eq!((lock.changing(), lock.take_failed(), lock.take_failed()), (false, Some(true), None));

    let mut lock = known(LOCKED);
    lock.toggle();
    let requests = sent(&mut lock, 20, 4000);
    assert_eq!((requests.len(), requests[19]), (20, (3820, 2, Some(Unlock))));
    assert_eq!(lock.next(4020, SECRET), Some((3, None)));
    assert_eq!((lock.changing(), lock.take_failed(), lock.state()), (false, Some(false), Some(LOCKED)));
}
#[test]
fn a_board_without_a_lock_is_soon_left_alone() {
    let mut lock = Lock::new();
    lock.page_opened();
    let requests = sent(&mut lock, 0, 60_000);
    assert_eq!(requests.iter().map(|r| r.0).collect::<Vec<_>>(), [0, 1000, 2000, 3000, 4000]);
}
#[test]
fn a_page_shows_the_locked_board_and_its_alarm() {
    use LockPage::{Alarm, Gone, Locked, None as No};
    // What the board says, or a lost link, or the user with "Close"; and what the remote shows then.
    enum Event {
        Says(u8),
        Lost,
        Closed,
    }
    use Event::*;
    let cases: [&[(Event, LockPage)]; 8] = [
        &[(Says(MOVED), Locked), (Says(ALARM), Alarm), (Says(ALARM), Alarm), (Says(LOCKED), Locked), (Closed, No)],
        &[
            (Closed, No),
            (Says(MOVED), No),
            (Lost, No),
            (Says(NO_VEHICLE), No),
            (Says(LOCKED), No),
            (Says(ALARM), Alarm),
        ],
        &[(Closed, No), (Says(UNLOCKED), No), (Says(LOCKED), Locked), (Lost, No), (Says(LOCKED), Locked)],
        // Moved again.
        &[(Says(ALARM), Alarm), (Closed, Locked), (Says(ALARM), Alarm), (Closed, Locked), (Closed, No)],
        &[(Says(ALARM), Alarm), (Closed, Locked), (Says(LOCKED), Locked), (Says(ALARM), Alarm), (Says(UNLOCKED), No)],
        // A restart of the board, where the alarm goes on.
        &[
            (Says(ALARM), Alarm),
            (Lost, Gone),
            (Says(NO_VEHICLE), Gone),
            (Says(ALARM), Alarm),
            (Lost, Gone),
            (Closed, No),
        ],
        &[(Says(ALARM), Alarm), (Closed, Locked), (Lost, No), (Says(NO_VEHICLE), No), (Says(ALARM), Alarm)],
        // The remote was off during the alarm.
        &[
            (Says(AFTER_ALARM), Locked),
            (Lost, Gone),
            (Says(AFTER_ALARM), Locked),
            (Closed, No),
            (Lost, No),
            (Says(AFTER_ALARM), No),
            (Says(ALARM), Alarm),
        ],
    ];
    for (case, events) in cases.into_iter().enumerate() {
        let mut lock = known(LOCKED);
        assert_eq!(lock.page(), Locked);
        for (i, (event, shown)) in events.iter().enumerate() {
            match event {
                Says(state) => {
                    lock.page_opened();
                    let (sequence, _) = lock.next(1000 * (i as i64 + 1), SECRET).unwrap();
                    lock.received(sequence, *state);
                }
                Lost => lock.link_lost(),
                Closed => lock.close_page(),
            }
            assert_eq!((lock.page(), lock.is_ringing()), (*shown, *shown == Alarm), "case {case}, event {i}");
        }
    }
    // It tells about an alarm that has ended, until the user closes the page.
    for (before, after) in [(ALARM, LOCKED), (LOCKED, AFTER_ALARM)] {
        let mut lock = known(before);
        lock.page_opened();
        let (sequence, _) = lock.next(1000, SECRET).unwrap();
        lock.received(sequence, after);
        assert!(lock.had_alarm());
        lock.close_page();
        assert!(!lock.had_alarm());
    }
    // Quiet while it unlocks, and another board knows nothing of it.
    let mut lock = known(ALARM);
    assert!(lock.is_ringing());
    lock.toggle();
    assert_eq!((lock.page(), lock.is_ringing()), (Alarm, false));
    lock.next(20, SECRET + 1);
    assert_eq!(lock.page(), No);
}
#[test]
fn closing_the_page_of_an_alarm_stops_it() {
    for before in [ALARM, AFTER_ALARM] {
        let mut lock = known(before);
        lock.close_page();
        let stop = Some(StopAlarm);
        assert_eq!(sent(&mut lock, 20, 420), [(20, 2, stop), (220, 2, stop), (420, 2, stop)]);
        assert!(!lock.is_ringing() && !lock.changing());
        lock.received(2, LOCKED);
        assert_eq!((lock.is_ringing(), lock.had_alarm(), lock.state()), (false, false, Some(LOCKED)));
        assert_eq!(sent(&mut lock, 440, 1000), [(1000, 3, None)]);
    }
    // Without an answer, it rings again.
    let mut lock = known(ALARM);
    lock.close_page();
    sent(&mut lock, 20, 4000);
    assert_eq!(lock.next(4020, SECRET), Some((3, None)));
    lock.received(3, ALARM);
    assert_eq!((lock.is_ringing(), lock.take_failed()), (true, None));
    // The user can unlock meanwhile.
    lock.close_page();
    assert_eq!(lock.next(4040, SECRET), Some((4, Some(StopAlarm))));
    lock.toggle();
    assert_eq!(lock.next(4060, SECRET), Some((5, Some(Unlock))));
    // Without an alarm, there is nothing to stop.
    let mut lock = known(LOCKED);
    lock.close_page();
    assert_eq!(lock.next(1000, SECRET), Some((2, None)));
}
#[test]
fn a_warning_is_told_once() {
    let mut lock = known(LOCKED);
    for (i, (state, warned)) in [
        (MOVED, true),
        (MOVED, false),
        (LOCKED, false),
        (MOVED, true),
        (ALARM, false),
        (MOVED, false),
        (AFTER_ALARM, false),
        (MOVED, true),
    ]
    .into_iter()
    .enumerate()
    {
        lock.page_opened();
        let (sequence, _) = lock.next(1000 * (i as i64 + 1), SECRET).unwrap();
        lock.received(sequence, state);
        assert_eq!((lock.take_warned(), lock.take_warned()), (warned, false), "{i}");
    }
}
#[test]
fn a_lost_link_or_another_board_forgets_everything() {
    for other_board in [false, true] {
        let mut lock = known(UNLOCKED);
        lock.toggle();
        assert_eq!(lock.next(20, SECRET), Some((2, Some(Change::Lock))));
        if !other_board {
            lock.link_lost();
        }
        assert_eq!(lock.next(200, SECRET + u32::from(other_board)), Some((3, None)));
        lock.received(2, LOCKED);
        assert_eq!((lock.state(), lock.changing(), lock.take_failed()), (None, false, None));
    }
}
