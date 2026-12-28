// Small gaps between GCC and MSVC.
#pragma once
#ifdef __cplusplus
#include <algorithm>
#include <memory>
#include <new>
#endif
#include <stdint.h>
#include <string.h>
#define __attribute__(x)
static inline size_t strlcpy(char *dst, const char *src, size_t size) {
  size_t n = strlen(src);
  if (size) {
    size_t c = n < size - 1 ? n : size - 1;
    memcpy(dst, src, c);
    dst[c] = 0;
  }
  return n;
}
#define IDF_DEPRECATED(x)
typedef struct esp_blockdev *esp_blockdev_handle_t;
