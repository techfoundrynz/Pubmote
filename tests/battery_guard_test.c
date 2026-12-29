#include "battery_guard.h"
#include <assert.h>
#include <stdio.h>

static bool read_at(BatteryGuard *guard, int64_t second, uint16_t mv) {
  return battery_guard_update(guard, second * 1000, mv, 3000, false);
}

int main(void) {
  // Empty after 5 s of low readings, and it stays empty
  BatteryGuard guard = {0};
  for (int s = 0; s < 5; s++)
    assert(!read_at(&guard, s, 2900));
  assert(read_at(&guard, 5, 2900));
  assert(read_at(&guard, 60, 2900));

  // One good reading or a cable starts again
  assert(!read_at(&guard, 61, 3000));
  assert(!read_at(&guard, 62, 2999));
  assert(!read_at(&guard, 66, 2999));
  assert(!battery_guard_update(&guard, 68000, 2999, 3000, true));
  for (int s = 70; s < 75; s++)
    assert(!read_at(&guard, s, 2999));
  assert(read_at(&guard, 75, 2999));

  // A long time with few readings is not enough
  guard = (BatteryGuard){0};
  assert(!read_at(&guard, 0, 2900));
  assert(!read_at(&guard, 100, 2900));

  // Failed readings never turn the remote off, and do not hide an empty battery
  guard = (BatteryGuard){0};
  for (int s = 0; s < 60; s++)
    assert(!read_at(&guard, s, 0));
  for (int s = 60; s < 65; s++) {
    assert(!read_at(&guard, s, 2900));
    assert(!read_at(&guard, s, 0));
  }
  assert(read_at(&guard, 65, 2900));

  puts("battery guard tests passed");
  return 0;
}
