use pm_core::control::connection::{ConnectionState::*, LinkEvent::*, check_link};

/// `DISCONNECTED` is final, whatever arrives and however long it lasts. The remote must
/// never connect again by itself.
#[test]
fn disconnected_is_final() {
    for now in [0, 1, 999, 30_001, 10_000_000] {
        for since in [0, now - 1, now] {
            for last_updated in [0, now - 1, now] {
                assert_eq!(check_link(Disconnected, now, since, last_updated), None);
            }
        }
    }
}
#[test]
fn limits_are_exact() {
    const GAP: i64 = 1000; // RECONNECTING_DURATION_MS and TIMEOUT_DURATION_MS in C
    const TIMEOUT: i64 = 30000;
    let now = 100_000;
    assert_eq!(check_link(Connected, now, 0, now - GAP), None);
    assert_eq!(check_link(Connected, now, 0, now - GAP - 1), Some(Stale { data_gap_ms: GAP + 1 }));
    for state in [Connecting, Reconnecting] {
        assert_eq!(check_link(state, now, now - TIMEOUT, now - GAP), None);
        assert_eq!(check_link(state, now, now - TIMEOUT, now - GAP + 1), Some(Up));
        // Giving up comes first, even with fresh telemetry.
        assert_eq!(check_link(state, now, now - TIMEOUT - 1, now), Some(GiveUp));
    }
    assert_eq!(check_link(Connecting, 10, 0, 0), None, "no telemetry yet");
}
