#pragma once
#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C"
{
#endif

  // Tracks failed reads of one stick axis, so an old value is not sent forever.
  // Portable: the caller supplies the time.
  typedef struct {
    bool read_failing;
    int64_t read_failed_since_ms;
  } StickGuard;

  void stick_guard_read_ok(StickGuard *guard);

  // Report a failed read. Returns true while the last value may still be held;
  // after that the axis must be neutral until a read succeeds.
  bool stick_guard_read_failed(StickGuard *guard, int64_t now_ms);

#ifdef __cplusplus
}
#endif
