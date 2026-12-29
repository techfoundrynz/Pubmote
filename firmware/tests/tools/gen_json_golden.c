// Writes golden vectors for firmware/crates/core/src/json.rs with the real cJSON 1.7.19:
//
//   gcc -I$CJSON firmware/tests/tools/gen_json_golden.c $CJSON/cJSON.c -lm -o gen
//   ./gen 1500 > firmware/tests/golden/console/json.txt
//
//   p <input as hex> <PrintUnformatted as hex, or - when cJSON rejects it>
//   n <bits of the double> <printed number>
#include "cJSON.h"
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static uint64_t state = 0x9E3779B97F4A7C15u;
static uint64_t next(void) {
  state ^= state << 13;
  state ^= state >> 7;
  state ^= state << 17;
  return state;
}
static void hex(const char *text) {
  for (; *text; ++text)
    printf("%02x", (unsigned char)*text);
}
static void parse(const char *text) {
  cJSON *value = cJSON_ParseWithOpts(text, NULL, 1);
  char *out = value ? cJSON_PrintUnformatted(value) : NULL;
  printf("p ");
  hex(text);
  printf(" ");
  if (out)
    hex(out);
  else
    printf("-");
  printf("\n");
  cJSON_free(out);
  cJSON_Delete(value);
}
static void number(double value) {
  uint64_t bits;
  memcpy(&bits, &value, sizeof(bits));
  cJSON *item = cJSON_CreateNumber(value);
  char *out = cJSON_PrintUnformatted(item);
  printf("n %016llx %s\n", (unsigned long long)bits, out);
  cJSON_free(out);
  cJSON_Delete(item);
}
static const char *const pieces[] = {
    "{", "}", "[", "]", ",", ":", "\"", "\"a\"", "\"a\":", "\"A\":1", "null", "true", "false", "nul", "1", "-1", "0", "01", "1.",
    ".5", "-.5", "1e5", "1.e2", "1e", "1e+", "2E-3", "-", "--1", "1-2", "+1", "1e999", "1e-999", "123456789012345678",
    "0.1", "1.7976931348623157e308", "4294967295", "-2147483649", " ", "\t", "\n", "\r", "\x01", "\\", "\\\"", "\\\\",
    "\\/", "\\b", "\\f", "\\n", "\\r", "\\t", "\\u", "\\u0041", "\\u00e9", "\\u20AC", "\\ud83d\\ude00", "\\ud83d",
    "\\ude00", "\\ud83d\\u0041", "\\u0000", "\\u12g4", "\\x", "\xc3\xa9", "\xf0\x9f\x98\x80", "\x7f", "\xef\xbb\xbf", "x",
};
#define COUNT (sizeof(pieces) / sizeof(pieces[0]))
static const char *piece(void) {
  return pieces[next() % COUNT];
}
// Mostly valid documents, with random damage.
static void grow(char *out, int depth) {
  uint64_t kind = next() % (depth > 3 ? 4 : 7);
  if (next() % 40 == 0) {
    strcat(out, piece());
    return;
  }
  if (kind < 2) {
    strcat(out, "\"");
    for (int i = next() % 4; i > 0; --i)
      strcat(out, pieces[COUNT - 30 + next() % 29]);
    strcat(out, "\"");
  }
  else if (kind < 4)
    strcat(out, pieces[10 + next() % 28]);
  else {
    int object = next() % 2;
    strcat(out, object ? "{" : "[");
    for (int i = next() % 4, first = 1; i > 0; --i, first = 0) {
      if (!first)
        strcat(out, next() % 30 ? "," : piece());
      if (object)
        strcat(out, next() % 3 ? "\"key\": " : "\"\\u006b2\" :");
      grow(out, depth + 1);
    }
    strcat(out, object ? "}" : "]");
  }
}
int main(int argc, char **argv) {
  int count = argc > 1 ? atoi(argv[1]) : 1500;
  static char text[1 << 20];
  static const char *const fixed[] = {
      "", " ", "{}", "[]", "{} garbage", "null", "{", "[1,]", "{\"a\":1,}", "{\"a\":1,\"a\":2}", "{\"a\" 1}", "\"\\u0000x\"", "\"\\",
      "\xef\xbb\xbf", "\xef\xbb\xbf{}", "\xef\xbb\xbf" "1", "[[[[[[1]]]]]]", "\"\\u00\"", "[1 2]", "{\"\":\"\"}", "\x01{}\x02",
  };
  for (size_t i = 0; i < sizeof(fixed) / sizeof(fixed[0]); ++i)
    parse(fixed[i]);
  for (size_t i = 0; i < COUNT; ++i)
    parse(pieces[i]);
  for (int depth = 999; depth <= 1001; ++depth) {
    memset(text, '[', depth);
    memset(text + depth, ']', depth);
    text[2 * depth] = 0;
    parse(text);
  }
  for (int i = 0; i < count; ++i) {
    text[0] = 0;
    if (i % 3)
      grow(text, 0);
    else
      for (int j = next() % 9; j >= 0; --j)
        strcat(text, piece());
    parse(text);
  }
  static const double numbers[] = {0, -0.0, 1, -1, 0.1, 0.5, 1.0 / 3, 2147483647, 2147483648.0, -2147483648.0, -2147483649.0,
      4294967295.0, 1e14, 1e15, 1e16, 1e17, 123456789012345680.0, 0.0001, 0.00001, 1e-5, 1.5e-5, 1e300, 5e-324, 2.2250738585072014e-308,
      1.7976931348623157e308, NAN, INFINITY, -INFINITY, 12345.678, 99999999999999.9, 999999999999999.9, 0.1 + 0.2, 16777215};
  for (size_t i = 0; i < sizeof(numbers) / sizeof(numbers[0]); ++i)
    number(numbers[i]);
  for (int i = 0; i < count; ++i) {
    double value;
    uint64_t bits = next();
    memcpy(&value, &bits, sizeof(value));
    number(value);
    // Uptime in the diagnostics reply: microseconds / 1000.
    number((double)(int64_t)(next() >> (20 + next() % 40)) / 1000);
  }
  return 0;
}
