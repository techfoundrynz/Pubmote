//! The wait of the console for a USB host.
use pm_hal::host_wait::{HostWait, Next};

/// A host that takes each packet after 1 ms, but nothing in `pause`. Returns how many of `packets` it got, and the end.
fn send(
    wait: &mut HostWait,
    start: u32,
    packets: u32,
    pause: core::ops::Range<u32>,
    host: impl Fn(u32) -> bool,
) -> (u32, u32) {
    let (mut now, mut full_from, mut sent) = (start, None::<u32>, 0);
    for _ in 0..packets {
        loop {
            let room = full_from.is_none_or(|from| (from + 1..=now).any(|t| !pause.contains(&t)));
            match wait.next(now, room, host(now)) {
                Next::Write => {
                    (full_from, sent) = (Some(now), sent + 1);
                    break;
                }
                Next::Wait => now += 5,
                Next::Drop => break,
            }
        }
    }
    (sent, now)
}

#[test]
fn a_pause_of_the_computer_loses_nothing() {
    for pause in [51, 200, 900] {
        assert_eq!(send(&mut HostWait::new(), 0, 500, 20..20 + pause, |_| true).0, 500, "{pause} ms");
    }
}
#[test]
fn a_port_that_nobody_reads_costs_one_wait() {
    let mut wait = HostWait::new();
    let (sent, end) = send(&mut wait, 0, 1000, 0..u32::MAX, |_| true);
    assert!(sent == 1 && (1000..1010).contains(&end), "{sent} {end}");
    // Much later: still no wait.
    assert_eq!(wait.next(end + 100_000, false, true), Next::Drop);
    // Somebody opens the port, and has the whole time again.
    assert_eq!(wait.next(end + 100_001, true, true), Next::Write);
    assert_eq!(wait.next(end + 100_002, false, true), Next::Wait);
}
#[test]
fn without_a_computer_nothing_waits() {
    let mut wait = HostWait::new();
    assert_eq!(send(&mut wait, 0, 100, 0..u32::MAX, |_| false), (0, 0));
    // Unplugged in the middle of a wait.
    let (_, end) = send(&mut wait, 0, 100, 0..u32::MAX, |now| now < 50);
    assert_eq!(end, 50);
}
#[test]
fn the_clock_may_wrap() {
    let start = u32::MAX - 100;
    let mut wait = HostWait::new();
    assert_eq!(wait.next(start, false, true), Next::Wait);
    assert_eq!(wait.next(start.wrapping_add(500), false, true), Next::Wait);
    assert_eq!(wait.next(start.wrapping_add(1000), false, true), Next::Drop);
}
