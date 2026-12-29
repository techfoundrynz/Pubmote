#pragma once
#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C"
{
#endif

  // Decides whether a stick reading can be trusted as a control input. Portable:
  // the caller supplies samples and time, one record per axis.
  typedef struct {
    bool faulted;
    bool settling;
    bool read_failing;
    int64_t good_since_ms;
    int64_t read_failed_since_ms;
  } StickGuard;

  typedef struct {
    int raw;         // Plain reading
    bool probed;     // Both pulled readings below succeeded
    int pulled_up;   // Reading with only the pin's pull-up on
    int pulled_down; // Reading with only the pin's pull-down on
  } StickSample;

  // The wiper is not driving the pin: the reading simply follows the pulls
  bool stick_guard_open(const StickSample *sample, int full_scale);

  // Reading sits on a supply rail that the calibrated travel stays clear of, as
  // happens when the stick's supply or ground wire breaks or the signal shorts
  bool stick_guard_on_rail(int raw, int cal_min, int cal_max, int full_scale);

  // Feed one completed sample. An unprobed one can't clear a fault, but doesn't
  // cause one either: the radio can interrupt the extra reads on ADC2.
  // `axis` is the converted value for sample->raw. Returns true when it may be
  // used; otherwise the axis must be neutral.
  bool stick_guard_update(StickGuard *guard, const StickSample *sample, float axis, int cal_min, int cal_max,
                          int full_scale, int64_t now_ms);

  // Report a failed read. Returns true while the last value may still be held.
  bool stick_guard_read_failed(StickGuard *guard, int64_t now_ms);

#ifdef __cplusplus
}
#endif
