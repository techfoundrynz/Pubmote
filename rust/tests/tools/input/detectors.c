// Movement and raise detector traces with a random walk that has gaps, shocks and invalid samples.
#include "rt.h"
#include "imu/movement_detector.h"
#include "imu/raise_detector.h"

int main(void) {
  for (uint32_t run = 1; run <= 24; run++) {
    movement_detector_t m;
    raise_detector_t r;
    movement_detector_reset(&m);
    raise_detector_reset(&r);
    uint32_t s = run * 7919;
    uint64_t now = 0;
    float x = 0, y = 0, z = 1, tx = 0, ty = 0, tz = 1;
    uint64_t h = FNV_START;
    unsigned moves = 0, raises = 0, was = 0;
    for (int i = 0; i < 20000; i++) {
      uint32_t k = lcg(&s);
      now += (k % 97 == 0) ? 100 + (k >> 8) % 900 : 45 + (k >> 8) % 12;
      if (k % 41 == 0) { // new pose
        tx = (int)(lcg(&s) % 2001) / 1000.0f - 1.0f;
        ty = (int)(lcg(&s) % 2001) / 1000.0f - 1.0f;
        tz = (int)(lcg(&s) % 2401) / 1000.0f - 1.0f;
      }
      x += (tx - x) * 0.25f;
      y += (ty - y) * 0.25f;
      z += (tz - z) * 0.25f;
      float ax = x + (int)(lcg(&s) % 41) / 1000.0f - 0.02f, ay = y, az = z;
      if (k % 211 == 0)
        az = 3.0f;
      if (k % 503 == 0)
        ax = NAN;
      bool valid = k % 53 != 0;
      bool moved = movement_detector_update(&m, now, ax, ay, az, valid);
      bool up = raise_detector_update(&r, now, ax, ay, az, valid);
      moves += moved;
      raises += up && !was;
      was = up;
      h = fnv(h, moved | up << 1);
      h = fnv(h, bits_of(m.baseline_x));
      h = fnv(h, bits_of(m.baseline_y));
      h = fnv(h, bits_of(m.baseline_z));
      h = fnv(h, bits_of(r.gravity_x));
      h = fnv(h, bits_of(r.gravity_y));
      h = fnv(h, bits_of(r.gravity_z));
      h = fnv(h, r.armed | r.initialized << 1 | m.moving << 2 | m.emitted << 3);
      if (i == 9 || i == 99)
        printf("state %lu %d %08lx %08lx %08lx\n", (unsigned long)run, i, (unsigned long)bits_of(m.baseline_x),
               (unsigned long)bits_of(r.gravity_x), (unsigned long)bits_of(r.gravity_z));
    }
    printf("run %lu %u %u %016llx\n", (unsigned long)run, moves, raises, (unsigned long long)h);
  }
  return 0;
}
