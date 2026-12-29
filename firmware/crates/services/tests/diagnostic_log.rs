//! What the diagnostic log keeps, and what it leaves out.
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use pm_core::log_ring::LogRing;
use pm_hal::{
    Pool,
    fake::{self, heap, log::emit, sync::deny_timed_locks},
    log::set_output,
};
use pm_services::diagnostic_log::*;

static CLEAR_DURING_OUTPUT: AtomicBool = AtomicBool::new(false);
static OUTPUT_CALLS: AtomicU32 = AtomicU32::new(0);
fn output(_line: &[u8]) {
    OUTPUT_CALLS.fetch_add(1, SeqCst);
    if CLEAR_DURING_OUTPUT.swap(false, SeqCst) {
        assert!(diagnostic_log_clear());
    }
}
fn snapshot() -> (String, u32, u32, u32) {
    let s = diagnostic_log_snapshot().unwrap();
    (String::from_utf8(s.text().to_vec()).unwrap(), s.overwritten, s.truncated, s.dropped)
}

#[test]
fn capture_and_failure_paths() {
    let _g = fake::start();
    set_output(output);
    heap::fail(Pool::Psram, true);
    assert!(!diagnostic_log_init());
    assert!(diagnostic_log_snapshot().is_none());
    heap::fail(Pool::Psram, false);
    // Not started yet.
    assert!(diagnostic_log_snapshot().is_none() && !diagnostic_log_clear());
    assert!(diagnostic_log_init());
    assert!(diagnostic_log_init());

    emit(b"\x1b[0;32mI (1) PUBMOTE-WIFI: connected\x1b[0m\n");
    emit(b"I (2) PUBREMOTE-CONSOLE: password=secret\n");
    emit(b"I (3) PUBREMOTE-CONNECTION: recovered\n");
    assert_eq!(snapshot().0, "I (1) PUBMOTE-WIFI: connected\nI (3) PUBREMOTE-CONNECTION: recovered\n");
    assert_eq!(snapshot().1, 0);

    deny_timed_locks(true);
    emit(b"W (4) PUBMOTE-WIFI: dropped\n");
    deny_timed_locks(false);
    emit(format!("E (5) PUBMOTE-OTA: {}", "x".repeat(999)).as_bytes());
    let (text, _, truncated, dropped) = snapshot();
    assert_eq!((truncated, dropped), (1, 1));
    // The line is cut, so that the mark fits into the record.
    assert_eq!(text.lines().last().unwrap(), format!("E (5) PUBMOTE-OTA: {} [truncated]", "x".repeat(370 - 19)));

    assert!(diagnostic_log_clear());
    for i in 0..1000 {
        emit(format!("I ({i}) PUBMOTE-WIFI: record {i}\n").as_bytes());
    }
    let (text, overwritten, truncated, dropped) = snapshot();
    assert!(text.len() <= DIAGNOSTIC_LOG_CAPACITY && overwritten > 0);
    assert_eq!((truncated, dropped), (0, 0));
    assert!(text.starts_with("I (") && text.ends_with("record 999\n") && !text.contains("record 0\n"));

    CLEAR_DURING_OUTPUT.store(true, SeqCst);
    emit(b"I (1001) PUBMOTE-WIFI: stale\n");
    let (text, overwritten, ..) = snapshot();
    assert!(text.is_empty() && overwritten == 0);

    emit(b"I (1002) PUBMOTE-WIFI: a\tb\x01c\rd \r\n");
    assert_eq!(snapshot().0, "I (1002) PUBMOTE-WIFI: a\tb.c d\n");

    heap::fail(Pool::Psram, true);
    assert!(diagnostic_log_snapshot().is_none());
    heap::fail(Pool::Psram, false);
    deny_timed_locks(true);
    assert!(diagnostic_log_snapshot().is_none() && !diagnostic_log_clear());
    deny_timed_locks(false);
    assert_eq!(OUTPUT_CALLS.load(SeqCst), 1007);
}

#[test]
fn ring_drops_whole_lines() {
    let mut storage = [0u8; 10];
    let mut ring = LogRing::new(&mut storage[..]);
    let read = |ring: &LogRing<&mut [u8]>| {
        let mut out = vec![0; ring.length];
        ring.copy(&mut out);
        String::from_utf8(out).unwrap()
    };
    ring.append(b"abc\n");
    ring.append(b"def\n");
    ring.append(b"gh\n");
    assert_eq!((read(&ring).as_str(), ring.overwritten), ("def\ngh\n", 1));
    ring.append(b"12345678901\n");
    assert_eq!(read(&ring), "def\ngh\n");
    ring.append(b"123456789\n");
    assert_eq!((read(&ring).as_str(), ring.overwritten), ("123456789\n", 3));
}
