//! What the remote asks a board about its lights, and what it shows meanwhile.
use pm_core::{
    control::lights::Lights,
    protocol::{BoardLights, LightsChange, lights::*},
};

const SECRET: u32 = 1234;
const STATE: BoardLights = BoardLights { flags: SET_UP | HAS_HIGH_BEAM, riding: 80, idle: 30, status: 20, max: 100 };
const READ: LightsChange = LightsChange { mask: 0, values: 0, riding: 0, idle: 0, status: 0 };
fn riding(percent: u8) -> LightsChange {
    LightsChange { mask: RIDING, riding: percent, ..READ }
}
/// The page of the lights, and a board that has answered request 1 at the time 0.
fn known() -> Lights {
    let mut lights = Lights::new();
    lights.set_read_interval(1000);
    assert_eq!(lights.view(), None);
    assert_eq!(lights.next(0, SECRET), Some((1, READ)));
    lights.received(1, STATE);
    lights
}
/// Everything that goes out up to `end`, in passes of 20 ms.
fn sent(lights: &mut Lights, from: i64, end: i64) -> Vec<(i64, u8, LightsChange)> {
    let passes = (from..=end).step_by(20);
    passes.filter_map(|now| lights.next(now, SECRET).map(|(sequence, change)| (now, sequence, change))).collect()
}

#[test]
fn each_page_has_its_own_rate() {
    let mut lights = known();
    assert_eq!(lights.view(), Some(STATE));
    assert_eq!(sent(&mut lights, 20, 2000), [(1000, 2, READ), (2000, 3, READ)]);
    lights.set_read_interval(0);
    assert_eq!(sent(&mut lights, 2020, 9000), []);
    lights.set_read_interval(5000);
    assert_eq!(lights.view(), Some(STATE), "the last state stays until the answer");
    assert_eq!(sent(&mut lights, 9020, 19020), [(9020, 4, READ), (14020, 5, READ), (19020, 6, READ)]);
}
#[test]
fn a_change_is_shown_at_once_and_repeated_five_times() {
    let mut lights = known();
    lights.change(&LightsChange { mask: ON, values: ON, ..READ });
    let on = BoardLights { flags: STATE.flags | ON, ..STATE };
    assert_eq!(lights.view(), Some(on));
    let requests = sent(&mut lights, 20, 600);
    assert_eq!(requests.iter().map(|r| r.0).collect::<Vec<_>>(), [20, 120, 220, 320, 420, 520]);
    assert!(requests.iter().all(|r| (r.1, r.2.mask, r.2.values) == (2, ON, ON)));
    assert_eq!(lights.view(), Some(on));
    // Given up: the state of the board again, and a new reading.
    assert_eq!(sent(&mut lights, 620, 1600), [(620, 3, READ)]);
    assert_eq!(lights.view(), Some(STATE));
    // The same change can be tried again.
    lights.change(&LightsChange { mask: ON, values: ON, ..READ });
    assert_eq!(sent(&mut lights, 1620, 1720).len(), 2);
}
#[test]
fn a_moving_slider_sends_ten_changes_a_second_and_the_last_one() {
    let mut lights = known();
    let mut requests = Vec::new();
    for step in 0..50 {
        lights.change(&riding(step + 1));
        requests.extend(lights.next(20 * i64::from(step), SECRET).map(|(sequence, change)| {
            lights.received(sequence, BoardLights { riding: change.riding, ..STATE });
            change.riding
        }));
    }
    assert_eq!(requests, [1, 6, 11, 16, 21, 26, 31, 36, 41, 46]);
    // Also if the page is closed meanwhile.
    lights.set_read_interval(0);
    assert_eq!(sent(&mut lights, 1000, 1080), [(1000, 12, riding(50))]);
    lights.received(12, BoardLights { riding: 50, ..STATE });
    assert_eq!(sent(&mut lights, 1100, 3000), []);
}
#[test]
fn an_answer_does_not_undo_a_newer_change() {
    let mut lights = known();
    lights.change(&riding(50));
    assert_eq!(lights.next(20, SECRET), Some((2, riding(50))));
    lights.change(&LightsChange { mask: IDLE | STATUS, idle: 10, status: 5, ..READ });
    lights.change(&riding(60));
    lights.received(2, BoardLights { riding: 50, ..STATE });
    assert_eq!(lights.view(), Some(BoardLights { riding: 60, idle: 10, status: 5, ..STATE }));
    let all = LightsChange { mask: RIDING | IDLE | STATUS, riding: 60, idle: 10, status: 5, ..READ };
    assert_eq!(sent(&mut lights, 40, 120), [(120, 3, all)]);
    // Too late: this was before the change.
    lights.received(2, STATE);
    assert_eq!(lights.view(), Some(BoardLights { riding: 60, idle: 10, status: 5, ..STATE }));
    lights.received(3, BoardLights { riding: 55, idle: 10, ..STATE });
    assert_eq!(lights.view(), Some(BoardLights { riding: 55, idle: 10, ..STATE }));
    // The same answer twice changes nothing.
    lights.received(3, STATE);
    assert_eq!(lights.view(), Some(BoardLights { riding: 55, idle: 10, ..STATE }));
}
#[test]
fn an_old_board_is_asked_five_times_per_connection() {
    let mut lights = Lights::new();
    lights.change(&riding(1)); // Nothing to change yet.
    assert_eq!(sent(&mut lights, 0, 1000), [], "no page wants to know");
    lights.set_read_interval(5000);
    let times = |requests: Vec<(i64, u8, LightsChange)>| requests.iter().map(|r| r.0).collect::<Vec<_>>();
    assert_eq!(times(sent(&mut lights, 1000, 4000)), [1000, 2000, 3000, 4000]);
    lights.set_read_interval(0);
    lights.set_read_interval(5000);
    assert_eq!(times(sent(&mut lights, 4020, 60_000)), [4020], "another page does not start it again");
    lights.link_lost();
    assert_eq!(times(sent(&mut lights, 61_000, 62_000)), [61_000, 62_000]);
    lights.received(7, STATE);
    assert_eq!(lights.view(), Some(STATE));
    // From now on the rate of the page counts, and a lost answer changes nothing.
    assert_eq!(sent(&mut lights, 62_020, 102_000).len(), 8);
}
#[test]
fn a_lost_link_or_another_board_forgets_everything() {
    for other_board in [false, true] {
        let mut lights = known();
        lights.change(&riding(50));
        assert_eq!(lights.next(20, SECRET), Some((2, riding(50))));
        let secret = if other_board { SECRET + 1 } else { SECRET };
        if !other_board {
            lights.link_lost();
        }
        assert_eq!(lights.next(200, secret), Some((3, READ)));
        lights.received(2, BoardLights { riding: 50, ..STATE });
        assert_eq!(lights.view(), None);
        lights.change(&riding(60));
        lights.received(3, STATE);
        assert_eq!(lights.view(), Some(STATE));
        assert_eq!(lights.next(400, secret), None);
    }
}
