#pragma once
#include "esp_err.h"
#include <stddef.h>
#include <stdint.h>
typedef struct {
  uint32_t address, size;
  char label[17];
  bool encrypted, readonly;
} esp_partition_t;
enum { ESP_PARTITION_TYPE_DATA = 1, ESP_PARTITION_SUBTYPE_DATA_NVS = 2 };
const esp_partition_t *esp_partition_find_first(int type, int subtype, const char *label);
esp_err_t esp_partition_read(const esp_partition_t *p, size_t offset, void *dst, size_t size);
esp_err_t esp_partition_read_raw(const esp_partition_t *p, size_t offset, void *dst, size_t size);
esp_err_t esp_partition_write(const esp_partition_t *p, size_t offset, const void *src, size_t size);
esp_err_t esp_partition_write_raw(const esp_partition_t *p, size_t offset, const void *src, size_t size);
esp_err_t esp_partition_erase_range(const esp_partition_t *p, size_t offset, size_t size);
