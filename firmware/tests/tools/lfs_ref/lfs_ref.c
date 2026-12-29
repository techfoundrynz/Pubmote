// Runs scripts against the original littlefs C library on emulated NOR flash, configured like esp_littlefs in
// the C++ firmware. One command per line on stdin, one answer per line on stdout. firmware/crates/hal/tests/fs.rs
// runs the same scripts against the Rust code. Every answer ends with the flash operation count and a checksum
// of the whole partition.
#include "lfs.h"
#include <setjmp.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define BLOCK 4096
#define MAX_BLOCKS 512
static uint8_t image[MAX_BLOCKS * BLOCK];
static uint32_t block_crc[MAX_BLOCKS];
static bool dirty[MAX_BLOCKS];
static uint32_t blocks = MAX_BLOCKS;
static unsigned ops;
static long cut_after = -1; // Write or erase operations left before the power fails.
static size_t cut_bytes;    // Bytes of the failing operation that still reach the flash.
static bool dead;

static jmp_buf assert_jump;
void ref_assert_failed(void) {
  longjmp(assert_jump, 1);
}

static uint32_t crc32(uint32_t crc, const void *data, size_t len) {
  static uint32_t table[256];
  if (!table[1])
    for (uint32_t i = 0; i < 256; i++) {
      uint32_t c = i;
      for (int k = 0; k < 8; k++)
        c = (c >> 1) ^ (c & 1 ? 0xEDB88320u : 0);
      table[i] = c;
    }
  crc = ~crc;
  for (size_t i = 0; i < len; i++)
    crc = table[(uint8_t)crc ^ ((const uint8_t *)data)[i]] ^ (crc >> 8);
  return ~crc;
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
static bool in_range(lfs_block_t block, lfs_off_t off, lfs_size_t size) {
  uint64_t start = (uint64_t)block * BLOCK + off;
  return start + size <= (uint64_t)blocks * BLOCK;
}
static int dev_read(const struct lfs_config *c, lfs_block_t block, lfs_off_t off, void *buffer, lfs_size_t size) {
  if (!in_range(block, off, size))
    return LFS_ERR_IO;
  memcpy(buffer, image + block * BLOCK + off, size);
  return 0;
}
static int dev_prog(const struct lfs_config *c, lfs_block_t block, lfs_off_t off, const void *buffer, lfs_size_t size) {
  if (!in_range(block, off, size))
    return LFS_ERR_IO;
  size_t n = allowed(size);
  for (size_t i = 0; i < n; i++)
    image[block * BLOCK + off + i] &= ((const uint8_t *)buffer)[i];
  dirty[block] = true;
  return dead ? LFS_ERR_IO : 0;
}
static int dev_erase(const struct lfs_config *c, lfs_block_t block) {
  if (!in_range(block, 0, BLOCK))
    return LFS_ERR_IO;
  memset(image + block * BLOCK, 0xff, allowed(BLOCK));
  dirty[block] = true;
  return dead ? LFS_ERR_IO : 0;
}
static int dev_sync(const struct lfs_config *c) {
  return 0;
}

// The values of esp_littlefs with the sdkconfig of the firmware.
static struct lfs_config cfg = {.read = dev_read, .prog = dev_prog, .erase = dev_erase, .sync = dev_sync,
                                .read_size = 128, .prog_size = 128, .block_size = BLOCK, .block_count = 0,
                                .block_cycles = 512, .cache_size = 512, .lookahead_size = 128};
static lfs_t lfs;
static bool mounted;

typedef struct {
  lfs_file_t file;
  uint8_t buffer[512];
  int64_t time;
  struct lfs_attr attr;
  struct lfs_file_config config;
} handle_t;
static handle_t kept; // Stays open over commands, like the staged upload of the game store.
static bool kept_open;

static int open_handle(handle_t *h, const char *path, int flags, int64_t time) {
  memset(h, 0, sizeof(*h));
  h->attr = (struct lfs_attr){'t', &h->time, sizeof(h->time)};
  h->config = (struct lfs_file_config){.buffer = h->buffer, .attrs = &h->attr, .attr_count = 1};
  int err = lfs_file_opencfg(&lfs, &h->file, path, flags, &h->config);
  if (err < 0)
    return err;
  if (flags != LFS_O_RDONLY) { // esp_littlefs syncs after opening.
    h->time = time;
    lfs_file_sync(&lfs, &h->file);
  }
  return 0;
}
static int write_pattern(handle_t *h, uint32_t len, uint32_t seed, uint32_t chunk) {
  uint8_t data[4096];
  while (len) {
    uint32_t n = len < chunk ? len : chunk;
    for (uint32_t i = 0; i < n; i++) {
      seed = seed * 1103515245u + 12345u;
      data[i] = (uint8_t)(seed >> 16);
    }
    lfs_ssize_t res = lfs_file_write(&lfs, &h->file, data, n);
    if (res < 0)
      return res;
    len -= n;
  }
  return 0;
}
static int close_handle(handle_t *h, int64_t time) {
  h->time = time;
  return lfs_file_close(&lfs, &h->file);
}

static int run(int n, char **w, char *out, size_t out_size) {
#define IS(text, count) (!strcmp(w[0], text) && n == (count) + 1)
  struct lfs_info info;
  int err;
  if (IS("blank", 1)) {
    blocks = (uint32_t)atol(w[1]);
    memset(image, 0xff, sizeof(image));
    memset(dirty, 1, sizeof(dirty));
    ops = 0, cut_after = -1, dead = false, mounted = false, kept_open = false;
    return 0;
  }
  if (IS("cut", 2)) {
    cut_after = atol(w[1]), cut_bytes = (size_t)atol(w[2]);
    return 0;
  }
  if (IS("poke", 2)) {
    uint32_t at = (uint32_t)atol(w[1]);
    image[at] = (uint8_t)strtoul(w[2], NULL, 16);
    dirty[at / BLOCK] = true;
    return 0;
  }
  if (IS("load", 1) || IS("save", 1)) {
    FILE *f = fopen(w[1], w[0][0] == 'l' ? "rb" : "wb");
    if (!f)
      exit(2);
    if (w[0][0] == 'l') {
      memset(image, 0xff, sizeof(image));
      blocks = (uint32_t)(fread(image, 1, sizeof(image), f) / BLOCK);
      memset(dirty, 1, sizeof(dirty));
      ops = 0, cut_after = -1, dead = false, mounted = false, kept_open = false;
    } else
      fwrite(image, BLOCK, blocks, f);
    fclose(f);
    return 0;
  }
  if (IS("format", 0)) { // format_from_efs
    bool was_mounted = mounted;
    if (mounted)
      lfs_unmount(&lfs);
    mounted = kept_open = false;
    cfg.block_count = blocks;
    err = lfs_format(&lfs, &cfg);
    cfg.block_count = 0;
    if (!err && was_mounted) {
      err = lfs_mount(&lfs, &cfg);
      mounted = !err;
    }
    return err;
  }
  if (IS("reboot", 0)) {
    cut_after = -1, dead = false, mounted = false, kept_open = false;
    err = lfs_mount(&lfs, &cfg);
    mounted = !err;
    return err;
  }
  if (!mounted)
    return -1000;
  if (IS("mkdir", 1))
    return lfs_mkdir(&lfs, w[1]);
  if (IS("rm", 1)) { // unlink or rmdir of esp_littlefs
    err = lfs_stat(&lfs, w[1], &info);
    return err ? err : lfs_remove(&lfs, w[1]);
  }
  if (IS("mv", 2))
    return lfs_rename(&lfs, w[1], w[2]);
  if (IS("stat", 1)) {
    err = lfs_stat(&lfs, w[1], &info);
    if (!err)
      snprintf(out, out_size, "%d:%u:%s", info.type, info.type == LFS_TYPE_REG ? info.size : 0, info.name);
    return err;
  }
  if (IS("time", 1)) {
    int64_t t = 0;
    err = lfs_getattr(&lfs, w[1], 't', &t, sizeof(t));
    if (err >= 0)
      snprintf(out, out_size, "%lld", (long long)t);
    return err;
  }
  if (IS("used", 0)) {
    snprintf(out, out_size, "%u", lfs.block_count);
    return lfs_fs_size(&lfs);
  }
  if (IS("ls", 1)) {
    lfs_dir_t dir;
    err = lfs_dir_open(&lfs, &dir, w[1]);
    if (err)
      return err;
    uint32_t crc = 0;
    int count = 0;
    while ((err = lfs_dir_read(&lfs, &dir, &info)) > 0) {
      if (!strcmp(info.name, ".") || !strcmp(info.name, ".."))
        continue;
      char text[300];
      int len = snprintf(text, sizeof(text), "%s:%u:%u;", info.name, info.type,
                         info.type == LFS_TYPE_REG ? info.size : 0);
      crc = crc32(crc, text, len);
      count++;
    }
    lfs_dir_close(&lfs, &dir);
    snprintf(out, out_size, "%d:%08x", count, crc);
    return err;
  }
  if (IS("read", 1)) {
    static handle_t h;
    err = open_handle(&h, w[1], LFS_O_RDONLY, 0);
    if (err)
      return err;
    uint8_t data[700];
    uint32_t crc = 0, len = 0;
    lfs_ssize_t got;
    while ((got = lfs_file_read(&lfs, &h.file, data, sizeof(data))) > 0) {
      crc = crc32(crc, data, got);
      len += got;
    }
    lfs_file_close(&lfs, &h.file);
    snprintf(out, out_size, "%u:%08x", len, crc);
    return got;
  }
  // write|append <path> <length> <seed> <chunk size>. The seed is also the time.
  if (IS("write", 4) || IS("append", 4)) {
    static handle_t h;
    int flags = LFS_O_WRONLY | LFS_O_CREAT | (w[0][0] == 'w' ? LFS_O_TRUNC : LFS_O_APPEND);
    uint32_t seed = (uint32_t)atol(w[3]);
    err = open_handle(&h, w[1], flags, seed);
    if (err)
      return err;
    err = write_pattern(&h, (uint32_t)atol(w[2]), seed, (uint32_t)atol(w[4]));
    int close_err = close_handle(&h, seed + 1);
    return err ? err : close_err;
  }
  if (IS("begin", 2)) {
    if (kept_open)
      return -1001;
    err = open_handle(&kept, w[1], LFS_O_WRONLY | LFS_O_CREAT | LFS_O_TRUNC, atol(w[2]));
    kept_open = !err;
    return err;
  }
  if (IS("chunk", 2) || IS("sync", 1) || IS("end", 1)) {
    if (!kept_open)
      return -1001;
    if (w[0][0] == 'c')
      return write_pattern(&kept, (uint32_t)atol(w[1]), (uint32_t)atol(w[2]), 4096);
    if (w[0][0] == 's') {
      kept.time = atol(w[1]);
      return lfs_file_sync(&lfs, &kept.file);
    }
    kept_open = false;
    return close_handle(&kept, atol(w[1]));
  }
  fprintf(stderr, "bad command %s\n", w[0]);
  exit(3);
}

int main(void) {
  static char line[1024], out[400];
  while (fgets(line, sizeof(line), stdin)) {
    char *words[8];
    int n = 0;
    for (char *t = strtok(line, " \r\n"); t && n < 8; t = strtok(NULL, " \r\n"))
      words[n++] = t;
    if (!n)
      continue;
    strcpy(out, "-");
    int result;
    if (setjmp(assert_jump)) {
      // The firmware restarts here.
      result = -2000;
      strcpy(out, "-");
      mounted = kept_open = false;
      cfg.block_count = 0;
    } else
      result = run(n, words, out, sizeof(out));
    uint32_t crc = 0;
    for (uint32_t b = 0; b < blocks; b++) {
      if (dirty[b])
        block_crc[b] = crc32(0, image + b * BLOCK, BLOCK);
      dirty[b] = false;
      crc = crc32(crc, &block_crc[b], 4);
    }
    printf("%d %s %u %08x\n", result, out, ops, crc);
    fflush(stdout);
  }
  return 0;
}
