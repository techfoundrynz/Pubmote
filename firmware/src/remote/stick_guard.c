#include "stick_guard.h"
#include <math.h>
#include <stddef.h>

// A connected 10k stick moves by about 5% of full scale between the ~45k pulls;
// an open pin swings nearly all of it. Even a 100k stick stays below 40%.
#define OPEN_SWING_PERCENT 70
// Within this of a rail counts as on it
#define RAIL_PERCENT 1
// The calibrated end must be this far from the rail before the rail is a fault
#define RAIL_MARGIN_PERCENT 4
// A contact has to stay good this long, with the stick near centre, to recover
#define RECOVER_MS 250
#define RECOVER_AXIS 0.15f
// ADC2 reads can fail briefly while the radio is busy; longer than this is stale
#define STALE_MS 200

static int percent_of(int full_scale, int percent) {
  return full_scale * percent / 100;
}

bool stick_guard_open(const StickSample *sample, int full_scale) {
  return sample->probed && sample->pulled_up - sample->pulled_down > percent_of(full_scale, OPEN_SWING_PERCENT);
}

bool stick_guard_on_rail(int raw, int cal_min, int cal_max, int full_scale) {
  const int rail = percent_of(full_scale, RAIL_PERCENT);
  const int margin = percent_of(full_scale, RAIL_MARGIN_PERCENT);
  return (raw <= rail && cal_min >= margin) || (raw >= full_scale - rail && cal_max <= full_scale - margin);
}

static void trip(StickGuard *guard) {
  guard->faulted = true;
  guard->settling = false;
}

bool stick_guard_update(StickGuard *guard, const StickSample *sample, float axis, int cal_min, int cal_max,
                        int full_scale, int64_t now_ms) {
  guard->read_failing = false;

  if (stick_guard_open(sample, full_scale) || stick_guard_on_rail(sample->raw, cal_min, cal_max, full_scale)) {
    trip(guard);
    return false;
  }

  if (!guard->faulted) {
    return true;
  }

  if (!sample->probed) {
    return false;
  }

  // Reconnecting with the stick deflected must not jump straight to that value
  if (!(fabsf(axis) <= RECOVER_AXIS)) {
    guard->settling = false;
    return false;
  }
  if (!guard->settling) {
    guard->settling = true;
    guard->good_since_ms = now_ms;
  }
  if (now_ms - guard->good_since_ms < RECOVER_MS) {
    return false;
  }

  guard->faulted = false;
  guard->settling = false;
  return true;
}

bool stick_guard_read_failed(StickGuard *guard, int64_t now_ms) {
  if (guard->faulted) {
    guard->settling = false;
    return false;
  }
  if (!guard->read_failing) {
    guard->read_failing = true;
    guard->read_failed_since_ms = now_ms;
  }
  if (now_ms - guard->read_failed_since_ms < STALE_MS) {
    return true;
  }
  trip(guard);
  return false;
}
