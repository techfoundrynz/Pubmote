//! How the remote locks a board, and what it believes meanwhile.
use pm_core::{control::lock::Lock, protocol::lock::*};

const SECRET: u32 = 1234;
const UNLOCKED: u8 = 0;
/// The menu, and a board that has answered request 1 at the time 0.
fn known(state: u8) -> Lock {
    let mut lock = Lock::new();
    lock.set_read_interval(1000);
    lock.toggle(); // Nothing to lock yet.
    assert_eq!(lock.next(0, SECRET), Some((1, None)));
    lock.received(1, state);
    assert_eq!((lock.state(), lock.changing()), (Some(state), false));
    lock
}
/// Everything that goes out up to `end`, in passes of 20 ms.
fn sent(lock: &mut Lock, from: i64, end: i64) -> Vec<(i64, u8, Option<bool>)> {
    let passes = (from..=end).step_by(20);
    passes.filter_map(|now| lock.next(now, SECRET).map(|(sequence, on)| (now, sequence, on))).collect()
}

#[test]
fn a_request_is_repeated_until_the_board_has_done_it() {
    for (before, after) in [(UNLOCKED, LOCKED), (LOCKED, UNLOCKED), (MOVED, UNLOCKED), (ALARM, UNLOCKED)] {
        let mut lock = known(before);
        let on = Some(after == LOCKED);
        lock.toggle();
        lock.toggle(); // A second press does not take it back.
        assert_eq!(sent(&mut lock, 20, 420), [(20, 2, on), (220, 2, on), (420, 2, on)]);
        lock.received(1, before); // Too late.
        assert_eq!((lock.state(), lock.changing()), (Some(before), true));
        lock.received(2, after);
        lock.received(2, after);
        assert_eq!((lock.state(), lock.changing(), lock.take_failed()), (Some(after), false, None));
        assert_eq!(sent(&mut lock, 440, 1000), [(1000, 3, None)]);
    }
}
#[test]
fn an_answer_to_a_reading_does_not_end_a_change() {
    let mut lock = known(UNLOCKED);
    assert_eq!(lock.next(1000, SECRET), Some((2, None)));
    lock.toggle();
    lock.received(2, UNLOCKED);
    assert!(lock.changing());
    assert_eq!(lock.next(1020, SECRET), Some((3, Some(true))));
}
#[test]
fn a_refusal_and_silence_are_reported_once() {
    let mut lock = known(RIDING);
    lock.toggle();
    assert_eq!(lock.next(20, SECRET), Some((2, Some(true))));
    lock.received(2, RIDING);
    assert_eq!((lock.changing(), lock.take_failed(), lock.take_failed()), (false, Some(true), None));

    let mut lock = known(LOCKED);
    lock.toggle();
    lock.set_read_interval(0); // Also with the menu closed.
    let requests = sent(&mut lock, 20, 9000);
    assert_eq!((requests.len(), requests[19]), (20, (3820, 2, Some(false))));
    assert_eq!((lock.changing(), lock.take_failed(), lock.state()), (false, Some(false), Some(LOCKED)));
}
#[test]
fn a_lost_link_or_another_board_forgets_everything() {
    for other_board in [false, true] {
        let mut lock = known(UNLOCKED);
        lock.toggle();
        assert_eq!(lock.next(20, SECRET), Some((2, Some(true))));
        if !other_board {
            lock.link_lost();
        }
        assert_eq!(lock.next(200, SECRET + u32::from(other_board)), Some((3, None)));
        lock.received(2, LOCKED);
        assert_eq!((lock.state(), lock.changing(), lock.take_failed()), (None, false, None));
    }
}
