#include "stick_guard.h"

// ADC2 reads can fail briefly while the radio is busy; longer than this is stale
#define STALE_MS 200

void stick_guard_read_ok(StickGuard *guard) {
  guard->read_failing = false;
}

bool stick_guard_read_failed(StickGuard *guard, int64_t now_ms) {
  if (!guard->read_failing) {
    guard->read_failing = true;
    guard->read_failed_since_ms = now_ms;
  }
  return now_ms - guard->read_failed_since_ms < STALE_MS;
}
