// Records sessions of the real ESP-IDF console for tests/line_editor.rs and
// tests/command_line.rs. Built by gen_console_golden.sh.
//
// Input lines on stdin:
//   r <hex>          a dumb-terminal session: banner and command loop
//   s <delay> <hex>  the same on a smart terminal; every read takes <delay> ms
//   a <hex>          split one line into arguments
// Output: the input line, then the output (or the arguments) as hex.
#define _GNU_SOURCE
#include "sdkconfig.h"
#include "esp_console.h"
#include "linenoise/linenoise.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/time.h>
#include <unistd.h>

static const unsigned char *input;
static size_t input_left;
static int key_delay;
static long now_ms;

int fake_gettimeofday(struct timeval *tv, void *zone) {
  (void)zone;
  tv->tv_sec = now_ms / 1000;
  tv->tv_usec = now_ms % 1000 * 1000;
  return 0;
}
static ssize_t read_input(int fd, void *out, size_t size) {
  (void)fd;
  (void)size;
  if (!input_left)
    return -1;
  --input_left;
  now_ms += key_delay;
  *(char *)out = *input == '\r' ? '\n' : *input;
  ++input;
  return 1;
}
void linenoiseSetReadCharacteristics(void) {}

static int show(int argc, char **argv) {
  for (int i = 0; i < argc; ++i)
    printf("%d[%s]", i, argv[i]);
  printf("\n");
  return argc == 1 ? 0 : argc == 2 ? 1 : -1;
}
#define COMMAND(name, text) {.command = name, .help = text, .func = show},
static const esp_console_cmd_t commands[] = {
#include "commands.inc"
};

static size_t unhex(const char *text, unsigned char *out) {
  size_t n = 0;
  for (unsigned value; sscanf(text, "%2x", &value) == 1; text += 2)
    out[n++] = value;
  out[n] = 0;
  return n;
}
static const char *error_name(int code) {
  return code == -1 ? "ESP_FAIL" : code == ESP_ERR_NO_MEM ? "ESP_ERR_NO_MEM" : "ERROR";
}
// esp_console_repl_task without its task and stdio setup.
static void repl(bool dumb) {
  linenoiseHistoryFree();
  linenoiseHistorySetMaxLen(32);
  linenoiseSetDumbMode(dumb);
  const char *prompt = dumb ? "pubconsole> " : "\033[0;32mpubconsole> \033[0m";
  printf("\r\n"
         "Type 'help' to get the list of commands.\r\n"
         "Use UP/DOWN arrows to navigate through command history.\r\n"
         "Press TAB when typing command name to auto-complete.\r\n");
  if (dumb)
    printf("\r\n"
           "Your terminal application does not support escape sequences.\n\n"
           "Line editing and history features are disabled.\n\n"
           "On Windows, try using Windows Terminal or Putty instead.\r\n");
  while (input_left) {
    char *line = linenoise(prompt);
    if (!line)
      continue;
    linenoiseHistoryAdd(line);
    int ret;
    esp_err_t err = esp_console_run(line, &ret);
    if (err == ESP_ERR_NOT_FOUND)
      printf("Unrecognized command\n");
    else if (err == ESP_ERR_INVALID_ARG) {
    }
    else if (err == ESP_OK && ret != ESP_OK)
      printf("Command returned non-zero error code: 0x%x (%s)\n", ret, error_name(ret));
    else if (err != ESP_OK)
      printf("Internal error: %s\n", error_name(err));
    linenoiseFree(line);
  }
}

int main(void) {
  FILE *result = fdopen(dup(1), "w");
  // In memory: linenoise calls fsync after every write.
  int capture = memfd_create("capture", 0);
  dup2(capture, 1);
  dup2(capture, 2);
  setvbuf(stdout, NULL, _IONBF, 0);

  esp_console_register_help_command();
  for (size_t i = 0; i < sizeof(commands) / sizeof(commands[0]); ++i)
    esp_console_cmd_register(&commands[i]);
  esp_console_config_t config = ESP_CONSOLE_CONFIG_DEFAULT();
  config.max_cmdline_length = 2048;
  config.max_cmdline_args = 32;
  config.hint_color = atoi("36"); // LOG_COLOR_CYAN
  esp_console_init(&config);
  esp_console_register_help_command();
  linenoiseSetMultiLine(1);
  linenoiseSetCompletionCallback(&esp_console_get_completion);
  linenoiseSetHintsCallback((linenoiseHintsCallback *)&esp_console_get_hint);
  linenoiseSetMaxLineLen(2048);
  linenoiseSetReadFunction(read_input);

  static char line[1 << 16];
  static unsigned char bytes[1 << 15];
  while (fgets(line, sizeof(line), stdin)) {
    line[strcspn(line, "\n")] = 0;
    if (ftruncate(1, 0) || lseek(1, 0, SEEK_SET))
      return 1;
    const char *data = strrchr(line, ' ') + 1;
    input = bytes;
    input_left = unhex(data, bytes);
    key_delay = line[0] == 's' ? atoi(line + 2) : 0;
    if (line[0] == 'a') {
      char *argv[32];
      size_t argc = esp_console_split_argv((char *)bytes, argv, 32);
      for (size_t i = 0; i < argc; ++i)
        printf("%s\n", argv[i]);
    }
    else
      repl(line[0] == 'r');
    fprintf(result, "%s ", line);
    long size = lseek(1, 0, SEEK_CUR);
    unsigned char *text = malloc(size + 1);
    if (pread(capture, text, size, 0) != size)
      return 1;
    for (long i = 0; i < size; ++i)
      fprintf(result, "%02x", text[i]);
    if (!size)
      fprintf(result, "-");
    fprintf(result, "\n");
    free(text);
  }
  return fclose(result);
}
