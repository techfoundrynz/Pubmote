#include "stick_guard.h"
#include <assert.h>
#include <math.h>
#include <stdio.h>

#define FULL 4095
// Calibrated ends of a typical stick, clear of both rails
#define MIN 300
#define MAX 3800

static int64_t now;

// A stick with source resistance `ohms` against the chip's ~45k pulls
static StickSample stick(int raw, double ohms) {
  const double k = 45000.0 / (45000.0 + ohms);
  StickSample s = {raw, true, (int)(FULL - (FULL - raw) * k), (int)(raw * k)};
  return s;
}

static StickSample unplugged(int raw) {
  StickSample s = {raw, true, FULL, 0};
  return s;
}

static bool feed(StickGuard *g, StickSample s, float axis) {
  now += 10;
  return stick_guard_update(g, &s, axis, MIN, MAX, FULL, now);
}

int main(void) {
  // A working stick is never blocked anywhere in its travel, from a stiff
  // Hall output to a 100k potentiometer (25k at mid travel)
  const double sources[] = {0, 100, 2500, 25000};
  for (unsigned i = 0; i < sizeof(sources) / sizeof(sources[0]); i++) {
    StickGuard g = {0};
    for (int raw = MIN; raw <= MAX; raw += 5)
      assert(feed(&g, stick(raw, sources[i]), 1));
  }

  // Default or full-range calibration must accept readings at the rails
  {
    StickGuard g = {0};
    StickSample low = stick(0, 100), high = stick(FULL, 100);
    assert(stick_guard_update(&g, &low, -1, 0, FULL, FULL, 1));
    assert(stick_guard_update(&g, &high, 1, 0, FULL, FULL, 2));
    assert(stick_guard_update(&g, &low, -1, 100, FULL, FULL, 3));
  }

  // Unplugged: neutral on the first sample, whatever level the pin floats at
  for (int raw = 0; raw <= FULL; raw += 5) {
    StickGuard g = {0};
    assert(feed(&g, stick(2048, 2500), 0));
    assert(!feed(&g, unplugged(raw), 1));
  }
  // Also when it was never plugged in
  {
    StickGuard g = {0};
    for (int i = 0; i < 1000; i++)
      assert(!feed(&g, unplugged(2048), 0));
  }

  // Broken supply or ground wire, or a short: held on a rail by the stick
  {
    StickGuard g = {0}, h = {0};
    assert(!feed(&g, stick(0, 2500), -1));
    assert(!feed(&h, stick(FULL, 2500), 1));
  }

  // Recovery needs a steady contact with the stick near centre
  {
    StickGuard g = {0};
    assert(!feed(&g, unplugged(2048), 0));
    for (int i = 0; i < 200; i++)
      assert(!feed(&g, stick(3500, 2500), 0.9f)); // Reconnected at full throttle
    for (int i = 0; i < 20; i++)
      assert(!feed(&g, stick(2048, 2500), 0));
    assert(!feed(&g, unplugged(2048), 0)); // Contact bounce restarts the wait
    int samples = 0;
    while (!feed(&g, stick(2048, 2500), 0))
      samples++;
    assert(samples == 25);
    assert(feed(&g, stick(3500, 2500), 0.9f));
    // An unusable axis value never counts as centred
    StickGuard n = {0};
    assert(!feed(&n, unplugged(2048), 0));
    for (int i = 0; i < 100; i++)
      assert(!feed(&n, stick(2048, 2500), NAN));
  }

  // A sample whose pull test failed is used as it is, but never clears a fault
  {
    StickGuard g = {0};
    StickSample plain = {3500, false, 0, 0};
    for (int i = 0; i < 1000; i++)
      assert(feed(&g, plain, 0.9f));
    assert(!feed(&g, unplugged(2048), 0));
    plain.raw = 2048;
    for (int i = 0; i < 1000; i++)
      assert(!feed(&g, plain, 0));
  }

  // Short read failures hold the last value; stale ones go neutral
  {
    StickGuard g = {0};
    assert(stick_guard_read_failed(&g, 1000));
    assert(stick_guard_read_failed(&g, 1190));
    now = 1190;
    assert(feed(&g, stick(3500, 2500), 0.9f)); // One good read clears the timer
    assert(stick_guard_read_failed(&g, 1300));
    assert(stick_guard_read_failed(&g, 1499));
    assert(!stick_guard_read_failed(&g, 1500));
    now = 1500;
    assert(!feed(&g, stick(3500, 2500), 0.9f));
    assert(!stick_guard_read_failed(&g, 1520));
  }

  puts("stick_guard: ok");
  return 0;
}
