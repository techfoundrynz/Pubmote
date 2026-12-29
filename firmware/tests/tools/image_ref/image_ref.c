// Runs the image check of ESP-IDF (`esp_image_verify` as the app calls it) on images from stdin.
// image_functions.inc is cut out of esp_image_format.c and bootloader_common_loader.c by build.py.
// Input line: <partition size> <chip rev> <block rev> <flags> <hex image>. Output line: <error> <image length>.
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>
#include <bcrypt.h>
#pragma comment(lib, "bcrypt.lib")
typedef int esp_err_t;
#define ESP_OK 0
#define ESP_FAIL -1
#define ESP_ERR_NO_MEM 0x101
#define ESP_ERR_INVALID_ARG 0x102
#define ESP_ERR_IMAGE_INVALID 0x2002
#define __attribute__(x)
#define WORD_ALIGNED_ATTR
#define PRIx32 "x"
#define PRIu32 "u"
#define ESP_LOGE(...) ((void)0)
#define ESP_LOGI(...) ((void)0)
#define ESP_LOGD(...) ((void)0)
#define ESP_LOGV(...) ((void)0)
#define ESP_LOG_ATTR_STR(s) s
#define MIN(a, b) ((a) < (b) ? (a) : (b))
#define bzero(p, n) memset(p, 0, n)
#define IS_FIELD_SET(rev_full) (((rev_full) != 65535) && ((rev_full) != 0))
#define ESP_CHIP_REV_ABOVE(rev, min_rev) ((min_rev) <= (rev))
#define ESP_EFUSE_BLK_REV_ABOVE(rev, min_rev) ESP_CHIP_REV_ABOVE(rev, min_rev)
#define ESP_IMAGE_HEADER_MAGIC 0xE9
#define ESP_IMAGE_MAX_SEGMENTS 16
#define ESP_IMAGE_MAX_FLASH_ADDR_SIZE (16 * 1024 * 1024)
#define ESP_ROM_CHECKSUM_INITIAL 0xEF
#define HASH_LEN 32
#define SPI_FLASH_MMU_PAGE_SIZE 0x10000
#define MMAP_ALIGNED_MASK (SPI_FLASH_MMU_PAGE_SIZE - 1)
#define SECURE_BOOT_CHECK_SIGNATURE 0
#define SOC_DROM_LOW 0x3C000000
#define SOC_DROM_HIGH 0x3E000000
#define SOC_IROM_LOW 0x42000000
#define SOC_IROM_HIGH 0x44000000
#define CONFIG_IDF_FIRMWARE_CHIP_ID 9
#define BASE 0x10000u
typedef int esp_chip_id_t;
typedef enum { ESP_IMAGE_BOOTLOADER, ESP_IMAGE_APPLICATION } esp_image_type;
typedef enum { ESP_IMAGE_VERIFY, ESP_IMAGE_VERIFY_SILENT } esp_image_load_mode_t;
typedef struct { uint32_t offset, size; } esp_partition_pos_t;
#pragma pack(push, 1)
typedef struct {
  uint8_t magic, segment_count, spi_mode, spi_size;
  uint32_t entry_addr;
  uint8_t wp_pin, spi_pin_drv[3];
  uint16_t chip_id;
  uint8_t min_chip_rev;
  uint16_t min_chip_rev_full, max_chip_rev_full;
  uint8_t reserved[4], hash_appended;
} esp_image_header_t;
typedef struct { uint32_t load_addr, data_len; } esp_image_segment_header_t;
typedef struct { uint8_t before[176]; uint16_t min_efuse_blk_rev_full, max_efuse_blk_rev_full; } esp_app_desc_t;
#pragma pack(pop)
typedef struct {
  uint32_t start_addr;
  esp_image_header_t image;
  esp_image_segment_header_t segments[ESP_IMAGE_MAX_SEGMENTS];
  uint32_t segment_data[ESP_IMAGE_MAX_SEGMENTS], image_len;
  uint8_t image_digest[32];
  uint32_t secure_version, mmu_page_size;
} esp_image_metadata_t;

// One 16 MB chip, 0xff behind the image.
static uint8_t flash[16 << 20];
static unsigned chip_rev, block_rev, flags;
static unsigned efuse_hal_chip_revision(void) { return chip_rev; }
static unsigned efuse_hal_blk_version(void) { return block_rev; }
static bool efuse_hal_get_disable_wafer_version_major(void) { return flags & 1; }
static bool efuse_hal_get_disable_blk_version_major(void) { return flags & 2; }
static bool __builtin_mul_overflow(uint32_t a, uint32_t b, uint32_t *r) { return (*r = a * b) != (uint64_t)a * b; }
static bool esp_cpu_dbgr_is_attached(void) { return false; }
static bool is_bootloader(uint32_t offset) { return false; }
static esp_err_t bootloader_flash_read(size_t src, void *dest, size_t size, bool decrypt) {
  if (src + size > sizeof(flash))
    return ESP_FAIL;
  memcpy(dest, flash + src, size);
  return ESP_OK;
}
static const void *bootloader_mmap(uint32_t src, uint32_t size) { return src + size > sizeof(flash) ? NULL : flash + src; }
static void bootloader_munmap(const void *p) {}
static uint32_t bootloader_mmap_get_free_pages(void) { return 200; }
typedef BCRYPT_HASH_HANDLE bootloader_sha256_handle_t;
static bootloader_sha256_handle_t bootloader_sha256_start(void) {
  BCRYPT_HASH_HANDLE h = NULL;
  BCryptCreateHash(BCRYPT_SHA256_ALG_HANDLE, &h, NULL, 0, NULL, 0, 0);
  return h;
}
static void bootloader_sha256_data(bootloader_sha256_handle_t h, const void *data, size_t len) {
  BCryptHashData(h, (PUCHAR)data, (ULONG)len, 0);
}
static void bootloader_sha256_finish(bootloader_sha256_handle_t h, uint8_t *digest) {
  uint8_t ignored[32];
  BCryptFinishHash(h, digest ? digest : ignored, 32, 0);
  BCryptDestroyHash(h);
}
static void bootloader_debug_buffer(const void *b, size_t n, const char *t) {}
#include "image_functions.inc"

// With the name of a firmware file: checks this one, in a slot of 0x6F0000 bytes on a chip of revision 0.2.
int main(int argc, char **argv) {
  static char hex[1 << 20];
  unsigned size;
  if (argc == 2) {
    FILE *f = fopen(argv[1], "rb");
    memset(flash, 0xff, sizeof(flash));
    if (!f || !fread(flash + BASE, 1, 0x6F0000, f) || fgetc(f) != EOF)
      return 1;
    chip_rev = 2, block_rev = 103;
    esp_partition_pos_t part = {BASE, 0x6F0000};
    esp_image_metadata_t data;
    esp_err_t err = esp_image_verify(ESP_IMAGE_VERIFY, &part, &data);
    printf("%d %u\n", err, data.image_len);
    return err != ESP_OK;
  }
  while (scanf("%u %u %u %u %1048575s", &size, &chip_rev, &block_rev, &flags, hex) == 5) {
    memset(flash, 0xff, sizeof(flash));
    for (size_t i = 0; hex[i]; i += 2) {
      char byte[3] = {hex[i], hex[i + 1], 0};
      flash[BASE + i / 2] = (uint8_t)strtoul(byte, NULL, 16);
    }
    esp_partition_pos_t part = {BASE, size};
    esp_image_metadata_t data;
    esp_err_t err = esp_image_verify(ESP_IMAGE_VERIFY, &part, &data);
    printf("%d %u\n", err, data.image_len);
  }
}
