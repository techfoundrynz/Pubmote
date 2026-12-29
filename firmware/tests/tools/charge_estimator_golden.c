// Writes tests/golden/charge_estimator.txt. Built and run by power_golden.py.
// The Rust test `random_curves_match_c` makes the same random steps.
#include "charge/charge_estimator.h"
#include <stdio.h>
#include <string.h>

static uint32_t state;
static uint32_t below(uint32_t n) {
  state ^= state << 13;
  state ^= state >> 17;
  state ^= state << 5;
  return state % n;
}
static uint64_t fnv(uint64_t hash, const void *data, size_t size) {
  const uint8_t *bytes = data;
  for (size_t i = 0; i < size; ++i)
    hash = (hash ^ bytes[i]) * 0x100000001b3ull;
  return hash;
}
static ChargeEstimateModel model;
static ChargeEstimateSession session;

int main(void) {
  for (uint32_t seed = 1; seed <= 40; ++seed) {
    state = seed * 2654435761u;
    charge_estimator_model_reset(&model);
    charge_estimator_session_reset(&session);
    uint64_t now = below(100000);
    for (int charge = 0; charge < 12; ++charge) {
      uint64_t hash = 0xcbf29ce484222325ull;
      unsigned shown = 0, learned = 0;
      const uint32_t steps = 100 + below(1500), full = 200 + below(3000), first = 3000 + below(1100);
      for (uint32_t step = 0; step <= steps; ++step) {
        const uint32_t kind = below(400);
        if (kind == 0)
          now += 11000;
        else if (kind == 1)
          now += 10000;
        else if (kind < 40)
          now += below(1000);
        else
          now += 1000 + below(12);
        const uint32_t mv = first + (4200 - first) * step / steps + below(9);
        const uint32_t ma = 20 + full - full * step / (steps + 1) + below(30);
        const bool done = step == steps, fault = below(3000) == 0;
        const bool result =
            charge_estimator_update(&model, &session, now, (uint16_t)mv, (uint16_t)ma, true, !done, done, fault);
        learned += result;
        shown += session.remaining_seconds != 0;
        const uint8_t flags[2] = {result, session.active};
        hash = fnv(hash, flags, 2);
        hash = fnv(hash, &session.remaining_seconds, 4);
        hash = fnv(hash, &session.voltage_mv, 4);
        hash = fnv(hash, &session.current_ma, 4);
      }
      printf("%u %d learned=%u shown=%u generation=%u %016llx %016llx\n", seed, charge, learned, shown,
             (unsigned)model.generation, (unsigned long long)hash,
             (unsigned long long)fnv(0xcbf29ce484222325ull, &model, sizeof(model)));
    }
  }
}
