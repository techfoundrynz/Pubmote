#include "stick_guard.h"
#include <assert.h>
#include <stdio.h>

int main(void) {
  StickGuard guard = {0};

  // A short failure keeps the last value, a longer one goes neutral
  assert(stick_guard_read_failed(&guard, 1000));
  assert(stick_guard_read_failed(&guard, 1199));
  assert(!stick_guard_read_failed(&guard, 1200));
  assert(!stick_guard_read_failed(&guard, 60000));

  // Any good read starts the time again
  stick_guard_read_ok(&guard);
  assert(stick_guard_read_failed(&guard, 60010));
  stick_guard_read_ok(&guard);
  assert(stick_guard_read_failed(&guard, 60300));
  assert(!stick_guard_read_failed(&guard, 60500));

  // Each axis has its own time
  StickGuard other = {0};
  assert(stick_guard_read_failed(&other, 60500));

  puts("stick guard tests passed");
  return 0;
}
