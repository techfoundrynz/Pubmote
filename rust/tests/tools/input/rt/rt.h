// Runtime for the golden generators: the firmware's compiler and C library, run in QEMU.
#pragma once
#include <math.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#ifdef __cplusplus
extern "C" {
#endif
static inline uint32_t bits_of(float f) {
  uint32_t u;
  memcpy(&u, &f, 4);
  return (u & 0x7fffffff) > 0x7f800000 ? 0x7fc00000 : u; // one bit pattern for every NaN
}
static inline float from_bits(uint32_t u) {
  float f;
  memcpy(&f, &u, 4);
  return f;
}
#define FNV_START 0xcbf29ce484222325ULL
static inline uint64_t fnv(uint64_t h, uint32_t v) {
  return (h ^ v) * 0x100000001b3ULL; // FNV-1a over 32-bit words
}
static inline uint32_t lcg(uint32_t *s) {
  *s = *s * 1664525u + 1013904223u;
  return *s ^ (*s >> 16);
}
#ifdef __cplusplus
}
#endif
