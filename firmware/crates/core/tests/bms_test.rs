//! What the remote asks a board about its BMS, and what it knows then.
use pm_core::{
    control::bms::{BMS_CELL_UNKNOWN, Bms},
    protocol::{BMS_SUMMARY, BoardBms, bms::*},
};

fn summary(cells: u8) -> BoardBms {
    BoardBms { cells, flags: FRESH, charge: 70, voltage: 7800, ..Default::default() }
}
fn part(cells: usize, millivolts: u16) -> Vec<[u8; 2]> {
    vec![millivolts.to_be_bytes(); cells]
}
/// The BMS page, after the answer to the request at the time 0.
fn page(cells: u8) -> Bms {
    let mut bms = Bms::new();
    bms.set_reads(1000, false);
    assert_eq!(bms.view(0), None);
    assert_eq!(bms.next(0), Some(BMS_SUMMARY));
    bms.summary_received(0, summary(cells));
    bms
}
/// Everything that goes out up to `end`, in passes of 20 ms.
fn sent(bms: &mut Bms, from: i64, end: i64) -> Vec<(i64, u8)> {
    (from..=end).step_by(20).filter_map(|now| bms.next(now).map(|first| (now, first))).collect()
}

#[test]
fn each_page_has_its_own_rate() {
    let mut bms = page(20);
    assert_eq!(sent(&mut bms, 20, 2000), [(1000, 255), (2000, 255)]);
    bms.set_reads(0, false);
    assert_eq!(sent(&mut bms, 2020, 9000), []);
    assert!(bms.available());
    bms.set_reads(5000, false);
    assert_eq!(sent(&mut bms, 9020, 19_020), [(9020, 255), (14_020, 255), (19_020, 255)]);
}
#[test]
fn an_old_board_is_asked_five_times_per_connection() {
    let mut bms = Bms::new();
    assert_eq!(sent(&mut bms, 0, 1000), [], "no page wants to know");
    bms.set_reads(5000, false);
    let all = |times: [i64; 5]| times.map(|at| (at, 255));
    assert_eq!(sent(&mut bms, 1000, 60_000), all([1000, 2000, 3000, 4000, 5000]));
    bms.set_reads(0, false);
    bms.set_reads(5000, false);
    assert_eq!(sent(&mut bms, 60_020, 90_000), [], "another page does not start it again");
    bms.link_lost();
    assert_eq!(sent(&mut bms, 90_020, 150_000), all([90_020, 91_020, 92_020, 93_020, 94_020]));
}
#[test]
fn cells_follow_the_summary_on_their_page() {
    let parts: [(u8, &[u8]); 7] =
        [(0, &[]), (15, &[0]), (20, &[0]), (24, &[0]), (32, &[0, 24]), (48, &[0, 24]), (50, &[0, 24, 48])];
    for (cells, parts) in parts {
        let mut bms = page(cells);
        bms.set_reads(1000, true);
        for from in [1000, 2000] {
            // One after the other behind every summary.
            let round = [&[255], parts].concat().into_iter().enumerate();
            let round: Vec<_> = round.map(|(i, first)| (from + 100 * i as i64, first)).collect();
            assert_eq!(sent(&mut bms, from, from + 980), round);
        }
        bms.set_reads(5000, false);
        assert_eq!(sent(&mut bms, 3000, 7980), [(3000, 255)]);
    }
}
#[test]
fn a_lost_part_keeps_the_old_cells() {
    let mut bms = page(50);
    assert_eq!(bms.view(0).unwrap().cells, [BMS_CELL_UNKNOWN; 50]);
    for from in [0, 24, 48] {
        bms.cells_received(from, &part(24.min(50 - from), 3900));
    }
    assert_eq!(bms.view(0).unwrap().cells, [3900; 50]);
    bms.cells_received(0, &part(24, 3800));
    bms.cells_received(48, &part(2, 3700 | 0x8000));
    bms.cells_received(50, &[]); // Past the end.
    let cells = bms.view(0).unwrap().cells;
    assert_eq!(
        (cells[23], cells[24], cells[47], cells[48], cells[49]),
        (3800, 3900, 3900, 0x8000 | 3700, 0x8000 | 3700)
    );
    // Another number of cells: nothing is known about them.
    bms.summary_received(20, summary(20));
    assert_eq!(bms.view(0).unwrap().cells, [BMS_CELL_UNKNOWN; 50]);
}
#[test]
fn values_get_old() {
    let old = |bms: &Bms, now| bms.view(now).unwrap().old;
    let mut bms = page(20);
    sent(&mut bms, 20, 3000);
    assert!(!old(&bms, 3000) && old(&bms, 3001));
    bms.summary_received(3100, summary(20));
    assert!(!old(&bms, 3100));
    // The board has not heard of the BMS for a while.
    bms.summary_received(3200, BoardBms { flags: 0, charge: 60, ..summary(20) });
    assert!(old(&bms, 3200) && !bms.available());
    assert_eq!(bms.view(3200).unwrap().summary.charge, 60);
    bms.summary_received(3300, summary(20));
    bms.cells_received(0, &part(20, 3900));
    // It is gone: the last values stay.
    bms.summary_received(3400, BoardBms::default());
    let view = bms.view(3400).unwrap();
    assert_eq!((view.old, view.summary, view.cells[19], bms.available()), (true, summary(20), 3900, false));
    bms.summary_received(3500, summary(20));
    assert!(bms.available() && !old(&bms, 3500));

    // A page that opens waits for its own answer.
    bms.set_reads(1000, false);
    assert!(!old(&bms, 9000));
    assert_eq!(bms.next(9000), Some(BMS_SUMMARY));
    assert!(!old(&bms, 12_000) && old(&bms, 12_001));
}
#[test]
fn a_bms_can_appear_late_and_a_lost_link_forgets_it() {
    let mut bms = page(0);
    assert!(!bms.available());
    bms.summary_received(5000, summary(20));
    assert!(bms.available());
    bms.link_lost();
    assert_eq!((bms.available(), bms.view(5000)), (false, None));
    bms.summary_received(5020, summary(20)); // It was on its way.
    assert_eq!((bms.available(), bms.view(5020)), (false, None));
}
