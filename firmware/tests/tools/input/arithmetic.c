// The replacement for madd.s against exact sums in double precision, and sqrtf() and division, which
// QEMU does run itself.
#include "rt.h"
static float once(double x, double rest) { // x + rest, rounded once; rest is far below x
  uint64_t u;
  memcpy(&u, &x, 8);
  if (rest != 0 && !(u & 1))
    u += (rest > 0) == (x > 0) ? 1 : -1;
  memcpy(&x, &u, 8);
  return (float)x;
}
__attribute__((noinline)) static float madd(float s, float a, float b) { return s + a * b; }
__attribute__((noinline)) static float msub(float s, float a, float b) { return s - a * b; }
static void check(const char *name, float got, float want) {
  static int bad;
  if (bits_of(got) == bits_of(want))
    return;
  printf("%s %08lx, want %08lx\n", name, (unsigned long)bits_of(got), (unsigned long)bits_of(want));
  if (++bad == 20)
    exit(1);
}
int main(void) {
  uint32_t seed = 1;
  for (int i = 0; i < 300000; i++) {
    uint32_t r = lcg(&seed);
    float a = from_bits((lcg(&seed) & 0x83ffffff) + 0x3c000000), b = from_bits((lcg(&seed) & 0x83ffffff) + 0x3c000000);
    float c = from_bits((r & 0x83ffffff) + 0x3c000000);
    double p = (double)a * b, sum = p + c, t = sum - p, rest = (p - (sum - t)) + (c - t);
    check("madd", madd(c, a, b), once(sum, rest));
    check("msub", msub(c, -a, b), once(sum, rest));
    check("div", a / b, (float)((double)a / b));
    check("sqrt", sqrtf(fabsf(a)), (float)sqrt(fabs(a)));
  }
  puts("ok");
  return 0;
}
