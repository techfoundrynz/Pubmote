// Runs the OTA boot selection of ESP-IDF on random `otadata` contents. ota_functions.inc is cut out of
// esp_ota_ops.c and bootloader_common*.c by build.py. Two OTA apps, no factory app, as in the firmware.
#include <assert.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
typedef int esp_err_t;
#define ESP_OK 0
#define ESP_ERR_INVALID_ARG 0x102
#define ESP_ERR_NOT_FOUND 0x105
#define ESP_LOGE(...) ((void)0)
#define ESP_LOGD(...) ((void)0)
#define MAX(a, b) ((a) > (b) ? (a) : (b))
#define MIN(a, b) ((a) < (b) ? (a) : (b))
#define OTA_SLOT(i) (i & 0x0F)
#define ESP_PARTITION_MMAP_DATA 0
#define ESP_PARTITION_MMAP_BLOCKS_WRITE 0
typedef enum { ESP_OTA_IMG_NEW, ESP_OTA_IMG_PENDING_VERIFY, ESP_OTA_IMG_VALID, ESP_OTA_IMG_INVALID,
               ESP_OTA_IMG_ABORTED, ESP_OTA_IMG_UNDEFINED = -1 } esp_ota_img_states_t;
typedef struct {
  uint32_t ota_seq;
  uint8_t seq_label[20];
  uint32_t ota_state;
  uint32_t crc;
} esp_ota_select_entry_t;
enum { ESP_PARTITION_TYPE_APP, ESP_PARTITION_TYPE_DATA };
enum { ESP_PARTITION_SUBTYPE_DATA_OTA = 0, ESP_PARTITION_SUBTYPE_APP_FACTORY = 0, ESP_PARTITION_SUBTYPE_APP_OTA_MIN = 0x10,
       ESP_PARTITION_SUBTYPE_APP_OTA_MAX = 0x20, ESP_PARTITION_SUBTYPE_APP_TEST = 0x20 };
typedef int esp_partition_subtype_t;
typedef int esp_partition_mmap_handle_t;
typedef struct { int type, subtype; uint32_t address, size, erase_size; } esp_partition_t;
static const esp_partition_t table[] = {{1, 0, 0xE000, 0x2000, 4096}, {0, 0x10, 0x10000, 0x6F0000, 4096},
                                        {0, 0x11, 0x700000, 0x6F0000, 4096}};
static uint8_t otadata[0x2000];
static const esp_partition_t *esp_partition_find_first(int type, int subtype, const char *label) {
  for (int i = 0; i < 3; i++)
    if (table[i].type == type && table[i].subtype == subtype)
      return &table[i];
  return NULL;
}
static esp_err_t esp_partition_mmap(const esp_partition_t *p, size_t o, size_t s, int m, const void **out, int *h) {
  *out = otadata;
  return ESP_OK;
}
static void esp_partition_munmap(int handle) {}
static esp_err_t esp_partition_erase_range(const esp_partition_t *p, size_t offset, size_t size) {
  memset(otadata + offset, 0xff, size);
  return ESP_OK;
}
static esp_err_t esp_partition_write(const esp_partition_t *p, size_t offset, const void *data, size_t size) {
  for (size_t i = 0; i < size; i++)
    otadata[offset + i] &= ((const uint8_t *)data)[i];
  return ESP_OK;
}
static uint32_t esp_rom_crc32_le(uint32_t crc, uint8_t const *buf, uint32_t len) {
  crc = ~crc;
  while (len--) {
    crc ^= *buf++;
    for (int i = 0; i < 8; i++)
      crc = (crc >> 1) ^ (crc & 1 ? 0xEDB88320u : 0);
  }
  return ~crc;
}
#include "ota_functions.inc"

static void print_entries(void) {
  for (int copy = 0; copy < 2; copy++) {
    for (int i = 0; i < 32; i++)
      printf("%02x", otadata[copy * 4096 + i]);
    printf(" ");
  }
}
int main(void) {
  srand(1);
  for (int round = 0; round < 400; round++) {
    memset(otadata, 0xff, sizeof(otadata));
    for (int copy = 0; copy < 2; copy++) {
      esp_ota_select_entry_t e;
      memset(&e, 0xff, sizeof(e));
      if (rand() % 5) {
        e.ota_seq = rand() % 4 ? rand() % 12 : 0xFFFFFFF0u + rand() % 16;
        const uint32_t states[] = {0, 1, 2, 3, 4, 0xffffffff, 0xffffffff, 0xffffffff};
        e.ota_state = states[rand() % 8];
        e.crc = bootloader_common_ota_select_crc(&e);
        if (rand() % 6 == 0)
          e.crc ^= 1u << (rand() % 32);
      }
      memcpy(otadata + copy * 4096, &e, sizeof(e));
    }
    // Close to the end of the range IDF overflows and never returns. No remote updates that often.
    uint32_t a = *(uint32_t *)otadata, b = *(uint32_t *)(otadata + 4096);
    if ((a > 0xFFFFFFF0u && a != ~0u) || (b > 0xFFFFFFF0u && b != ~0u))
      continue;
    print_entries();
    const esp_partition_t *boot = esp_ota_get_boot_partition();
    int slot = rand() % 3;
    esp_err_t err = esp_rewrite_ota_data(ESP_PARTITION_SUBTYPE_APP_OTA_MIN + slot);
    printf("%x %d %x ", boot ? boot->address : 0, slot, err);
    print_entries();
    boot = esp_ota_get_boot_partition();
    printf("%x\n", boot ? boot->address : 0);
  }
}
