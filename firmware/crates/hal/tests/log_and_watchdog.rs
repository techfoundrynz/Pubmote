use pm_hal::{line_ring::LineRing, watchdog_table::WatchdogTable};

#[test]
fn lines_come_out_in_order_across_the_end_of_the_buffer() {
    let mut ring = LineRing::new(10).unwrap();
    let mut out = [0; 4];
    let mut all = Vec::new();
    for n in 0..50u8 {
        assert!(ring.push(&[n, n + 100, b'\n']));
        while let len @ 1.. = ring.take(&mut out) {
            all.extend_from_slice(&out[..len]);
        }
    }
    let expected: Vec<u8> = (0..50).flat_map(|n| [n, n + 100, b'\n']).collect();
    assert_eq!(all, expected);
}
#[test]
fn a_full_ring_drops_whole_lines_and_counts_them() {
    let mut ring = LineRing::new(8).unwrap();
    assert!(ring.push(b"12345"));
    assert!(!ring.push(b"6789"));
    assert!(ring.push(b"678"));
    assert!(!ring.push(b"9"));
    let mut out = [0; 16];
    assert_eq!(ring.take(&mut out), 8);
    assert_eq!(&out[..8], b"12345678");
    assert_eq!((ring.take_dropped(), ring.take_dropped()), (2, 0));
}
#[test]
fn a_line_larger_than_the_ring_is_dropped() {
    let mut ring = LineRing::new(4).unwrap();
    assert!(!ring.push(b"12345"));
    assert_eq!(ring.take(&mut [0; 8]), 0);
}
#[test]
fn take_line_stops_after_a_line_feed() {
    // The buffer wraps inside the second line.
    let mut ring = LineRing::new(8).unwrap();
    assert!(ring.push(b"abcde\n"));
    let mut out = [0; 4];
    assert_eq!((ring.take_line(&mut out), &out), (4, b"abcd"));
    assert!(ring.push(b"fg\nhi\n"));
    let mut lines = Vec::new();
    while let len @ 1.. = ring.take_line(&mut out) {
        lines.push(out[..len].to_vec());
    }
    assert_eq!(lines, [&b"e\n"[..], b"fg\n", b"hi\n"]);
}

#[test]
fn hardware_is_fed_once_every_entry_reported() {
    let mut table = WatchdogTable::new();
    let ui = table.add(c"ui", 1).unwrap();
    let power = table.add(c"power", 0).unwrap();
    assert!(!table.feed(ui));
    assert!(!table.feed(ui), "one entry cannot stand in for another");
    let late: Vec<_> = table.late().map(|e| (e.name, e.core)).collect();
    assert_eq!(late, [(c"power", 0)]);
    assert!(table.feed(power));
    assert_eq!(table.late().count(), 2, "a new round starts");
}
#[test]
fn removing_the_last_missing_entry_ends_the_round() {
    let mut table = WatchdogTable::new();
    let ui = table.add(c"ui", 1).unwrap();
    let boot = table.add(c"main", 0).unwrap();
    assert!(!table.feed(ui));
    assert!(table.remove(boot));
    assert!(table.feed(ui));
    for _ in 1..32 {
        table.add(c"more", 0).unwrap();
    }
    assert!(table.add(c"too many", 0).is_none());
}
