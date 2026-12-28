/* Prints what the C library of the C++ firmware returns. See make.py. */
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

int p_snprintf(char *, size_t, const char *, ...);
float p_strtof(const char *, char **);
#define MATH(X) X(sinf) X(cosf) X(tanf) X(asinf) X(acosf) X(expf) X(logf) X(log2f) X(log10f) X(sqrtf) X(floorf) X(ceilf)
#define MATH2(X) X(atan2f) X(powf) X(fmodf)
#define DECLARE(f) float p_##f(float);
#define DECLARE2(f) float p_##f(float, float);
MATH(DECLARE)
MATH2(DECLARE2)

static char page[8192];
static int used;
static void flush(void) {
  for (int at = 0; at < used;)
    at += write(1, page + at, used - at);
  used = 0;
}
static void out(const char *text) {
  size_t size = strlen(text);
  if (used + size > sizeof(page))
    flush();
  memcpy(page + used, text, size);
  used += size;
}
static uint32_t seed = 2463534242u;
static uint32_t next(void) {
  seed ^= seed << 13;
  seed ^= seed >> 17;
  return seed ^= seed << 5;
}
static uint32_t bits(float v) {
  uint32_t b;
  memcpy(&b, &v, 4);
  return b;
}
/* Mostly everyday sizes, and any bit pattern now and then. */
static float value(void) {
  uint32_t r = next();
  float v;
  switch (r % 8) {
  case 0:
    r = next();
    memcpy(&v, &r, 4);
    return isnan(v) ? 1.0f : v;
  case 1: return (float)(int)(next() % 20001 - 10000) / 8;     /* ties */
  case 2: return (float)(int)(next() % 20001 - 10000) / 100;
  case 3: return (float)(int)(next() % 2001 - 1000) / 10;
  case 4: return (float)next() / 4294967296.0f;
  case 5: return (float)(int)next();
  case 6: return ldexpf((float)(next() % 1000), (int)(next() % 40) - 20);
  default: return ((float)next() / 4294967296.0f - 0.5f) * 200;
  }
}
static char line[600], result[500];
static void number(const char *format, double v) {
  uint64_t b;
  memcpy(&b, &v, 8);
  int n = p_snprintf(result, sizeof(result), format, v);
  snprintf(line, sizeof(line), "F|%08lx%08lx|%s|%d|%s\n", (unsigned long)(b >> 32), (unsigned long)b, format, n, result);
  out(line);
}
static void integer(const char *format, int v) {
  int n = p_snprintf(result, sizeof(result), format, v);
  snprintf(line, sizeof(line), "I|%d|%s|%d|%s\n", v, format, n, result);
  out(line);
}
static void parse(const char *text) {
  char *end;
  float v = p_strtof(text, &end);
  snprintf(line, sizeof(line), "S|%s|%08lx|%d\n", text, (unsigned long)bits(v), (int)(end - text));
  out(line);
}

int main(void) {
  static uint64_t tls[32]; /* for picolibc's errno */
  __asm__ volatile("wur.threadptr %0" : : "r"(tls));
  __asm__ volatile("wsr.cpenable %0; rsync" : : "r"(1)); /* the FPU */
  static const char *const plain[] = {"%.7g", "%.9g", "%.0f", "%.1f", "%.2f"};
  static const char *const odd[] = {"%f", "%.3f", "%.10f", "%.20f", "%5.1f", "%-9.2f|", "%+.1f", "% .1f", "%08.2f", "%#.0f",
                                    "%e", "%.0e", "%.3E", "%.20e", "%g", "%G", "%#g", "%.0g", "%.3g", "%12.4g", "%.17g",
                                    "%a", "%.0a", "%.1a", "%.3A", "%.13a", "%.20a", "%020.4a", "%-14g|", "%+g", "%.99f"};
  static const double special[] = {0.0, -0.0, 0.5, 1.5, 2.5, 3.5, -0.5, 0.05f, 0.05, 0.25, 0.35, 0.45, 9.95, 9.95f, 9.96, 9.5, 99.5, 0.06,
                                   0.006, 1e-5, 1e-4, 9.9999e-5, 123456789.0, 1e7, 9999999.0, 1e10, 1e16, 1e17, 1e38, 3.4028234663852886e38,
                                   1.401298464324817e-45, 1e-20, INFINITY, -INFINITY, NAN, 12.5, 10.0, 9.94, 9.949, 9.951, 100.0, 1e21, 1e22, 1e23};
  for (unsigned i = 0; i < sizeof(special) / sizeof(*special); i++) {
    for (unsigned f = 0; f < sizeof(plain) / sizeof(*plain); f++)
      number(plain[f], special[i]);
    for (unsigned f = 0; f < sizeof(odd) / sizeof(*odd); f++)
      number(odd[f], special[i]);
  }
  for (int i = 0; i < 600; i++) {
    float v = value();
    for (unsigned f = 0; f < sizeof(plain) / sizeof(*plain); f++)
      number(plain[f], v);
    number(odd[i % (sizeof(odd) / sizeof(*odd))], v);
  }
  static const char *const ints[] = {"%d", "%5d", "%-5d|", "%05d", "%+d", "% d", "%.3d", "%8.3d", "%-8.3d|", "%.0d", "%i", "%u", "%x", "%X", "%#x",
                                     "%#X", "%08x", "%#010x", "%o", "%#o", "%#.5o", "%.5x", "%#.5x", "%-#8x|", "%02X", "p%+d", "%-05d|", "%+05d", "%c", "%3c", "%-3c|"};
  static const int whole[] = {0, 1, -1, 7, 42, -42, 255, 65, 1000, 123456, -123456, 2147483647, -2147483647 - 1};
  for (unsigned i = 0; i < sizeof(whole) / sizeof(*whole); i++)
    for (unsigned f = 0; f < sizeof(ints) / sizeof(*ints); f++)
      if (strchr(ints[f], 'c') == NULL || (whole[i] > 32 && whole[i] < 127))
        integer(ints[f], whole[i]);

  static const char *const texts[] = {
      "0", "1", "-1", "+1", " 2.5", "0.1", ".5", "5.", ".", "", "x", "1e", "1e+", "1e5", "1E-5", "1e50", "1e-50", "1e-46", "1e39", "3.4028235e38",
      "3.4028236e38", "1.17549435e-38", "1.4e-45", "0.7e-45", "0.7853981633974483", "3.14159265358979323846", "123456789", "1234567890",
      "1234567895", "12345678949999", "12345678950000", "12345678950001", "123456788500000", "16777217", "16777219", "33554435", "0.30000001192092896",
      "0x10", "0x", "0xg", "0x.8", "0x1p4", "0x1p", "0x1.8p1", "0x1.fffffep127", "0x1.ffffffp127", "0x1p-149", "0x1p-150", "0x1.8p-150", "0x123456789",
      "0x1000001", "0x1000003", "0x1000001000", "00x5", "0.x5", "1x5", "0X1P-2", "0x1.000001", "0x1.000003", "0x1.0000011", "99999999999999999999",
      "0.000000000000000000000000000001", "1e99999999999", "1.5abc", "-0", "-0x1p1", "1..2", "0x.p1", "-.5e1", "1e5.5"};
  for (unsigned i = 0; i < sizeof(texts) / sizeof(*texts); i++)
    parse(texts[i]);
  for (int i = 0; i < 700; i++) {
    static const char *const forms[] = {"%.7g", "%.9g", "%.12g", "%.3f", "%.10e", "%.6a", "%a"};
    p_snprintf(result, 100, forms[i % 7], (double)value());
    parse(result);
  }

#define CASES(f) \
  for (int i = 0; i < 400; i++) { \
    float x = value(); \
    snprintf(line, sizeof(line), "M|" #f "|%08lx||%08lx\n", (unsigned long)bits(x), (unsigned long)bits(p_##f(x))); \
    out(line); \
  }
#define CASES2(f) \
  for (int i = 0; i < 400; i++) { \
    float x = value(), y = i % 2 ? value() : (float)(int)(next() % 21 - 10); \
    snprintf(line, sizeof(line), "M|" #f "|%08lx|%08lx|%08lx\n", (unsigned long)bits(x), (unsigned long)bits(y), \
             (unsigned long)bits(p_##f(x, y))); \
    out(line); \
  }
  MATH(CASES)
  MATH2(CASES2)
  flush();
  return 0;
}
