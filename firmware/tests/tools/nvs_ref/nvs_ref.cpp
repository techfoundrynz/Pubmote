// Runs scripts against the original ESP-IDF NVS library on an emulated 20 KB partition. One command per line
// on stdin, one answer per line on stdout. firmware/crates/hal/tests/nvs_golden.rs runs the same scripts against
// the Rust code. Every answer ends with the flash operation count and the CRC32 of the whole partition.
#include "esp_partition.h"
#include "esp_rom_crc.h"
#include "nvs.h"
#include "nvs_flash.h"
#include "nvs_partition_manager.hpp"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <string>
#include <vector>

static const uint32_t SIZE = 0x5000;
static uint8_t flash_image[SIZE];
static unsigned ops;
static long cut_after = -1; // Write or erase operations left before the power fails.
static size_t cut_bytes;    // Bytes of the failing operation that still reach the flash.
static bool dead;
static FILE *nvs_input = stdin;
static esp_partition_t partition = {0x9000, SIZE, "nvs", false, false};

uint32_t esp_rom_crc32_le(uint32_t crc, uint8_t const *buf, uint32_t len) {
  crc = ~crc;
  while (len--) {
    crc ^= *buf++;
    for (int i = 0; i < 8; i++)
      crc = (crc >> 1) ^ (crc & 1 ? 0xEDB88320u : 0);
  }
  return ~crc;
}
const esp_partition_t *esp_partition_find_first(int, int, const char *label) {
  return !label || !strcmp(label, "nvs") ? &partition : NULL;
}
esp_err_t esp_partition_read(const esp_partition_t *, size_t offset, void *dst, size_t size) {
  if (offset > SIZE || size > SIZE - offset)
    return ESP_ERR_INVALID_SIZE;
  memcpy(dst, flash_image + offset, size);
  return ESP_OK;
}
esp_err_t esp_partition_read_raw(const esp_partition_t *p, size_t offset, void *dst, size_t size) {
  return esp_partition_read(p, offset, dst, size);
}
static size_t allowed(size_t size) {
  ++ops;
  if (dead)
    return 0;
  if (cut_after == 0) {
    dead = true;
    return cut_bytes < size ? cut_bytes : size;
  }
  if (cut_after > 0)
    --cut_after;
  return size;
}
esp_err_t esp_partition_write(const esp_partition_t *, size_t offset, const void *src, size_t size) {
  if (offset > SIZE || size > SIZE - offset)
    return ESP_ERR_INVALID_SIZE;
  size_t n = allowed(size);
  for (size_t i = 0; i < n; i++)
    flash_image[offset + i] &= ((const uint8_t *)src)[i];
  return dead ? ESP_ERR_FLASH_OP_FAIL : ESP_OK;
}
esp_err_t esp_partition_write_raw(const esp_partition_t *p, size_t offset, const void *src, size_t size) {
  return esp_partition_write(p, offset, src, size);
}
esp_err_t esp_partition_erase_range(const esp_partition_t *, size_t offset, size_t size) {
  if (offset > SIZE || size > SIZE - offset)
    return ESP_ERR_INVALID_SIZE;
  memset(flash_image + offset, 0xff, allowed(size));
  return dead ? ESP_ERR_FLASH_OP_FAIL : ESP_OK;
}

// Not built on the host; the firmware does not encrypt NVS.
esp_err_t nvs::NVSPartitionManager::secure_init_partition(const char *, nvs_sec_cfg_t *) {
  return ESP_FAIL;
}

static std::vector<uint8_t> pattern(size_t len, uint32_t seed, bool text) {
  std::vector<uint8_t> v(len);
  for (auto &b : v) {
    seed = seed * 1103515245u + 12345u;
    b = text ? 'a' + (seed >> 16) % 26 : uint8_t(seed >> 16);
  }
  return v;
}
static uint32_t crc(const void *data, size_t len) {
  return esp_rom_crc32_le(0, (const uint8_t *)data, uint32_t(len));
}
static void answer(esp_err_t err, const std::string &value = "-") {
  printf("%x %s %u %08x\n", err, value.c_str(), ops, crc(flash_image, SIZE));
}

template <typename T, typename F> static esp_err_t get_int(F f, nvs_handle_t h, const char *key, std::string &out) {
  T v = 0;
  esp_err_t err = f(h, key, &v);
  if (err == ESP_OK)
    out = std::to_string(v);
  return err;
}
static esp_err_t get(nvs_handle_t h, const char *key, const std::string &type, std::string &out) {
  if (type == "u8") return get_int<uint8_t>(nvs_get_u8, h, key, out);
  if (type == "i8") return get_int<int8_t>(nvs_get_i8, h, key, out);
  if (type == "u16") return get_int<uint16_t>(nvs_get_u16, h, key, out);
  if (type == "i16") return get_int<int16_t>(nvs_get_i16, h, key, out);
  if (type == "u32") return get_int<uint32_t>(nvs_get_u32, h, key, out);
  if (type == "i32") return get_int<int32_t>(nvs_get_i32, h, key, out);
  if (type == "u64") return get_int<uint64_t>(nvs_get_u64, h, key, out);
  if (type == "i64") return get_int<int64_t>(nvs_get_i64, h, key, out);
  size_t len = 0;
  esp_err_t err = type == "str" ? nvs_get_str(h, key, NULL, &len) : nvs_get_blob(h, key, NULL, &len);
  if (err != ESP_OK)
    return err;
  std::vector<uint8_t> v(len + 1);
  err = type == "str" ? nvs_get_str(h, key, (char *)v.data(), &len) : nvs_get_blob(h, key, v.data(), &len);
  if (err == ESP_OK) {
    char text[40];
    snprintf(text, sizeof(text), "%u:%08x", unsigned(len), crc(v.data(), len));
    out = text;
  }
  return err;
}
static esp_err_t set(nvs_handle_t h, const char *key, const std::string &type, const char *a, uint32_t seed) {
  long long i = strtoll(a, NULL, 10);
  unsigned long long u = strtoull(a, NULL, 10);
  if (type == "u8") return nvs_set_u8(h, key, uint8_t(u));
  if (type == "i8") return nvs_set_i8(h, key, int8_t(i));
  if (type == "u16") return nvs_set_u16(h, key, uint16_t(u));
  if (type == "i16") return nvs_set_i16(h, key, int16_t(i));
  if (type == "u32") return nvs_set_u32(h, key, uint32_t(u));
  if (type == "i32") return nvs_set_i32(h, key, int32_t(i));
  if (type == "u64") return nvs_set_u64(h, key, u);
  if (type == "i64") return nvs_set_i64(h, key, i);
  std::vector<uint8_t> v = pattern(size_t(u), seed, type == "str");
  if (type == "str") {
    v.push_back(0);
    return nvs_set_str(h, key, (const char *)v.data());
  }
  return nvs_set_blob(h, key, v.data(), v.size());
}

int main() {
  if (!ops && !flash_image[0]) // settings_ref.cpp calls this again and again.
    memset(flash_image, 0xff, SIZE);
  char line[512];
  while (fgets(line, sizeof(line), nvs_input)) {
    char c[16] = "", ns[260] = "", key[64] = "", type[8] = "", a[32] = "0";
    unsigned seed = 0;
    int n = sscanf(line, "%15s %255s %63s %7s %31s %u", c, ns, key, type, a, &seed);
    std::string cmd = c, out = "-";
    nvs_handle_t h = 0;
    if (n < 1 || cmd[0] == '#') {
      continue;
    } else if (cmd == "blank") {
      nvs_flash_deinit();
      memset(flash_image, 0xff, SIZE);
      ops = 0, cut_after = -1, dead = false;
      answer(ESP_OK);
    } else if (cmd == "init") {
      answer(nvs_flash_init());
    } else if (cmd == "erase") {
      answer(nvs_flash_erase());
    } else if (cmd == "cut") { // cut <operations> <bytes>
      cut_after = atol(ns), cut_bytes = size_t(atol(key));
      answer(ESP_OK);
    } else if (cmd == "reboot") {
      nvs_flash_deinit();
      cut_after = -1, dead = false;
      answer(nvs_flash_init());
    } else if (cmd == "poke") { // poke <offset> <hex value>: plain corruption
      flash_image[atol(ns) % SIZE] = uint8_t(strtoul(key, NULL, 16));
      answer(ESP_OK);
    } else if (cmd == "set") {
      esp_err_t err = nvs_open(ns, NVS_READWRITE, &h);
      if (err == ESP_OK)
        err = set(h, key, type, a, seed);
      nvs_close(h);
      answer(err);
    } else if (cmd == "get") {
      esp_err_t err = nvs_open(ns, NVS_READONLY, &h);
      if (err == ESP_OK)
        err = get(h, key, type, out);
      nvs_close(h);
      answer(err, out);
    } else if (cmd == "find") {
      nvs_type_t t = NVS_TYPE_ANY;
      esp_err_t err = nvs_open(ns, NVS_READONLY, &h);
      if (err == ESP_OK)
        err = nvs_find_key(h, key, &t);
      nvs_close(h);
      answer(err, err ? "-" : std::to_string(int(t)));
    } else if (cmd == "del") {
      esp_err_t err = nvs_open(ns, NVS_READWRITE, &h);
      if (err == ESP_OK)
        err = nvs_erase_key(h, key);
      nvs_close(h);
      answer(err);
    } else if (cmd == "delall") {
      esp_err_t err = nvs_open(ns, NVS_READWRITE, &h);
      if (err == ESP_OK)
        err = nvs_erase_all(h);
      nvs_close(h);
      answer(err);
    } else if (cmd == "stats") {
      nvs_stats_t s;
      esp_err_t err = nvs_get_stats(NULL, &s);
      if (err != ESP_OK)
        s = {}; // Partly filled.
      answer(err, std::to_string(s.used_entries) + "," + std::to_string(s.free_entries) + "," +
                      std::to_string(s.available_entries) + "," + std::to_string(s.total_entries) + "," +
                      std::to_string(s.namespace_count));
    } else if (cmd == "load" || cmd == "save") { // rest of the line is the path
      std::string path = std::string(line).substr(5);
      path.erase(path.find_last_not_of("\r\n") + 1);
      FILE *f = fopen(path.c_str(), cmd == "load" ? "rb" : "wb");
      if (!f)
        return 2;
      if (cmd == "load") {
        nvs_flash_deinit();
        fread(flash_image, 1, SIZE, f);
        cut_after = -1, dead = false;
      } else
        fwrite(flash_image, 1, SIZE, f);
      fclose(f);
      answer(ESP_OK);
    } else {
      return 3;
    }
    fflush(stdout);
  }
}
