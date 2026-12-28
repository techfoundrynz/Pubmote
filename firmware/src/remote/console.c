#include "remote/radio_session.h"
#include "remote/settings_store.h"

#include "build_metadata.h"
#include "cJSON.h"
#include "config.h"
#include "driver/usb_serial_jtag.h"
#include "esp_console.h"
#include "esp_core_dump.h"
#include "esp_heap_caps.h"
#include "esp_log.h"
#include "esp_stdio.h"
#include "esp_timer.h"
#include "games/game_store.h"
#include "linenoise/linenoise.h"
#include "powermanagement.h"
#include "remoteinputs.h"
#include "settings.h"
#include "settings_console.h"
#include "utilities/diagnostic_log.h"
#include <stdio.h>
#if TEST_MODE
  #include "display.h"
  #include "esp_heap_caps.h"
  #include "esp_timer.h"
  #include <inttypes.h>
#endif
#include <stdlib.h>
#include <string.h>

// https://github.com/espressif/esp-idf/blob/master/examples/system/console/basic/main/console_example_main.c

static const char *TAG = "PUBREMOTE-CONSOLE";
#define PROMPT_STR "pubconsole"

static int diagnostics_command(int argc, char **argv) {
  if (argc == 2 && strcmp(argv[1], "clear") == 0) {
    bool cleared = diagnostic_log_clear();
    printf("{\"kind\":\"diagnostics_clear\",\"ok\":%s}\n", cleared ? "true" : "false");
    return cleared ? 0 : 1;
  }
  if (argc != 1) {
    puts("{\"kind\":\"diagnostics\",\"ok\":false,\"error\":\"Usage: diagnostics [clear]\"}");
    return 1;
  }
  diagnostic_snapshot_t snapshot;
  bool captured = diagnostic_log_snapshot(&snapshot);
  cJSON *reply = cJSON_CreateObject();
  bool ok =
      reply && cJSON_AddStringToObject(reply, "kind", "diagnostics") && cJSON_AddNumberToObject(reply, "version", 1) &&
      cJSON_AddBoolToObject(reply, "ok", true) && cJSON_AddBoolToObject(reply, "capture_available", captured) &&
      cJSON_AddStringToObject(reply, "build_id", BUILD_ID) && cJSON_AddStringToObject(reply, "hardware", HW_TYPE) &&
      cJSON_AddNumberToObject(reply, "uptime_ms", (double)esp_timer_get_time() / 1000) &&
      cJSON_AddNumberToObject(reply, "internal_free", heap_caps_get_free_size(MALLOC_CAP_INTERNAL)) &&
      cJSON_AddNumberToObject(reply, "internal_min", heap_caps_get_minimum_free_size(MALLOC_CAP_INTERNAL)) &&
      cJSON_AddNumberToObject(reply, "internal_largest", heap_caps_get_largest_free_block(MALLOC_CAP_INTERNAL)) &&
      cJSON_AddNumberToObject(reply, "psram_free", heap_caps_get_free_size(MALLOC_CAP_SPIRAM)) &&
      cJSON_AddNumberToObject(reply, "overwritten", snapshot.overwritten) &&
      cJSON_AddNumberToObject(reply, "truncated", snapshot.truncated) &&
      cJSON_AddNumberToObject(reply, "dropped", snapshot.dropped) &&
      cJSON_AddStringToObject(reply, "log", captured ? snapshot.text : "");
  char *text = ok ? cJSON_PrintUnformatted(reply) : NULL;
  bool printed = text != NULL;
  if (text)
    puts(text);
  else
    puts("{\"kind\":\"diagnostics\",\"ok\":false,\"error\":\"Out of memory\"}");
  cJSON_free(text);
  cJSON_Delete(reply);
  diagnostic_log_snapshot_free(&snapshot);
  return printed ? 0 : 1;
}

static void register_diagnostics_command(void) {
  const esp_console_cmd_t cmd = {
      .command = "diagnostics",
      .help = "Read recent radio/OTA logs and memory metrics as JSON, or clear the capture.",
      .func = diagnostics_command,
  };
  ESP_ERROR_CHECK(esp_console_cmd_register(&cmd));
}

#if TEST_MODE
static int get_render_stats(int argc, char **argv) {
  (void)argc;
  (void)argv;
  printf("render_stats frames=%" PRIu32 " time_us=%" PRIi64 "\n", display_get_frame_count(), esp_timer_get_time());
  printf("render_memory internal_free=%u internal_min=%u psram_free=%u psram_largest=%u\n",
         (unsigned)heap_caps_get_free_size(MALLOC_CAP_INTERNAL),
         (unsigned)heap_caps_get_minimum_free_size(MALLOC_CAP_INTERNAL),
         (unsigned)heap_caps_get_free_size(MALLOC_CAP_SPIRAM),
         (unsigned)heap_caps_get_largest_free_block(MALLOC_CAP_SPIRAM));
  return 0;
}

static void register_render_stats_command(void) {
  const esp_console_cmd_t cmd = {
      .command = "render_stats",
      .help = "Read the rendered frame counter and uptime in microseconds.",
      .func = &get_render_stats,
  };
  ESP_ERROR_CHECK(esp_console_cmd_register(&cmd));
}
#endif

static int get_version(int argc, char **argv) {
  (void)argc;
  (void)argv;
  printf("version: %d.%d.%d\n", VERSION_MAJOR, VERSION_MINOR, VERSION_PATCH);
  printf("variant: %s\n", RELEASE_VARIANT);
  printf("hardware: %s\n", HW_TYPE);
  printf("build_date: %s %s\n", __DATE__, __TIME__);
  printf("build_id: %s\n", BUILD_ID);
  return 0;
}

static void register_version_command() {
  esp_console_cmd_t cmd = {
      .command = "version",
      .help = "Get information about the current firmware build.\n"
              "This command returns the version number, build date, and build ID.",
      .hint = NULL,
      .func = &get_version,
  };
  ESP_ERROR_CHECK(esp_console_cmd_register(&cmd));
}

static int reboot_command(int argc, char **argv) {
  (void)argc;
  (void)argv;
  ESP_LOGI(TAG, "Rebooting...");
  esp_restart();
  return 0;
}

static void register_reboot_command() {
  esp_console_cmd_t cmd = {
      .command = "reboot",
      .help = "Reboot the device",
      .hint = NULL,
      .func = &reboot_command,
  };
  ESP_ERROR_CHECK(esp_console_cmd_register(&cmd));
}

static int shutdown_command(int argc, char **argv) {
  (void)argc;
  (void)argv;
  enter_sleep();
  return 0;
}

static void register_shutdown_command() {
  esp_console_cmd_t cmd = {
      .command = "shutdown",
      .help = "Shutdown the device and enter sleep mode",
      .hint = NULL,
      .func = &shutdown_command,
  };
  ESP_ERROR_CHECK(esp_console_cmd_register(&cmd));
}

static esp_err_t erase_settings(void *context) {
  (void)context;
  return radio_session_reset_settings();
}

static void erase_finished(esp_err_t result, void *context) {
  (void)context;
  if (result != ESP_OK) {
    ESP_LOGE(TAG, "Failed to erase flash: %s", esp_err_to_name(result));
    return;
  }
  ESP_LOGI(TAG, "Flash memory erased successfully.");
  esp_restart();
}

static int erase_command(int argc, char **argv) {
  (void)argc;
  (void)argv;
  ESP_LOGI(TAG, "Erasing flash memory...");
  esp_err_t err = radio_session_run(erase_settings, erase_finished, NULL);
  if (err != ESP_OK) {
    ESP_LOGE(TAG, "Failed to queue flash erase: %s", esp_err_to_name(err));
    return -1;
  }
  return 0;
}

static void register_erase_command() {
  esp_console_cmd_t cmd = {
      .command = "erase",
      .help = "Erase the flash memory",
      .hint = NULL,
      .func = &erase_command,
  };
  ESP_ERROR_CHECK(esp_console_cmd_register(&cmd));
}

static void register_get_settings_command() {
  esp_console_cmd_t cmd = {
      .command = "settings",
      .help = "Get settings values and metadata as one JSON object, echoing an optional request id",
      .func = &console_get_settings,
  };
  ESP_ERROR_CHECK(esp_console_cmd_register(&cmd));
}

static void register_save_settings_command() {
  esp_console_cmd_t cmd = {
      .command = "save_settings",
      .help = "Save a JSON object of changed settings (one escaped, quoted argument) with an optional request id",
      .func = &console_save_settings,
  };
  ESP_ERROR_CHECK(esp_console_cmd_register(&cmd));
}

static int crash_command(int argc, char **argv) {
  (void)argc;
  (void)argv;
  printf("Forcing a crash for testing backtrace decoding...\n");
  int *ptr = NULL;
  *ptr = 42; // Dereference NULL pointer to cause a crash
  return 0;
}

static void register_crash_command() {
  esp_console_cmd_t cmd = {
      .command = "crash",
      .help = "Force a crash to test backtrace decoding",
      .hint = NULL,
      .func = &crash_command,
  };
  ESP_ERROR_CHECK(esp_console_cmd_register(&cmd));
}

static esp_err_t check_and_validate_coredump() {
  esp_err_t err = esp_core_dump_image_check();
  if (err != ESP_OK) {
    if (err == ESP_ERR_INVALID_SIZE || err == ESP_ERR_INVALID_CRC) {
      printf("coredump: corrupt (err=%d), erasing...\n", err);
      esp_core_dump_image_erase();
    }
    return err;
  }
  return ESP_OK;
}

static int coredump_info_command(int argc, char **argv) {
  (void)argc;
  (void)argv;
  if (check_and_validate_coredump() != ESP_OK) {
    printf("coredump: none\n");
    return 0;
  }

  esp_core_dump_summary_t *summary = malloc(sizeof(esp_core_dump_summary_t));
  if (summary == NULL) {
    printf("Failed to allocate memory for core dump summary\n");
    return -1;
  }
  esp_err_t err = esp_core_dump_get_summary(summary);
  if (err == ESP_OK) {
    printf("coredump: found\n");
  }
  else {
    printf("coredump: none\n");
  }
  free(summary);
  return 0;
}

static void register_coredump_info_command() {
  esp_console_cmd_t cmd = {
      .command = "coredump_info",
      .help = "Check for existence of a core dump",
      .hint = NULL,
      .func = &coredump_info_command,
  };
  ESP_ERROR_CHECK(esp_console_cmd_register(&cmd));
}

static int coredump_print_command(int argc, char **argv) {
  (void)argc;
  (void)argv;
  if (check_and_validate_coredump() != ESP_OK) {
    printf("coredump: none\n");
    return 0;
  }

  esp_core_dump_summary_t *summary = malloc(sizeof(esp_core_dump_summary_t));
  if (summary == NULL) {
    printf("Failed to allocate memory for core dump summary\n");
    return -1;
  }
  esp_err_t err = esp_core_dump_get_summary(summary);
  if (err == ESP_OK) {
    printf("coredump_task: %s\n", summary->exc_task);
    printf("coredump_backtrace:\n");
    printf("Backtrace:");
    for (int i = 0; i < summary->exc_bt_info.depth; i++) {
      printf(" 0x%lx", summary->exc_bt_info.bt[i]);
    }
    printf("\n");
  }
  else {
    printf("No core dump found or failed to parse (err=%d)\n", err);
  }
  free(summary);
  return 0;
}

static void register_coredump_print_command() {
  esp_console_cmd_t cmd = {
      .command = "coredump_print",
      .help = "Print the backtrace from the stored core dump",
      .hint = NULL,
      .func = &coredump_print_command,
  };
  ESP_ERROR_CHECK(esp_console_cmd_register(&cmd));
}

static int coredump_erase_command(int argc, char **argv) {
  (void)argc;
  (void)argv;
  esp_err_t err = esp_core_dump_image_erase();
  if (err == ESP_OK) {
    printf("Core dump erased successfully\n");
  }
  else {
    printf("Failed to erase core dump (err=%d)\n", err);
  }
  return 0;
}

static void register_coredump_erase_command() {
  esp_console_cmd_t cmd = {
      .command = "coredump_erase",
      .help = "Erase the stored core dump",
      .hint = NULL,
      .func = &coredump_erase_command,
  };
  ESP_ERROR_CHECK(esp_console_cmd_register(&cmd));
}

static int complete_command(int argc, char **argv) {
  if (argc != 2) {
    ESP_LOGE(TAG, "Usage: complete <prefix>");
    return -1;
  }

  linenoiseCompletions lc = {0};
  esp_console_get_completion(argv[1], &lc);

  for (size_t i = 0; i < lc.len; i++) {
    printf("%s\n", lc.cvec[i]);
  }

  for (size_t i = 0; i < lc.len; i++) {
    free(lc.cvec[i]);
  }
  if (lc.cvec) {
    free(lc.cvec);
  }
  return 0;
}

static void register_complete_command() {
  esp_console_cmd_t cmd = {
      .command = "complete",
      .help = "Get autocompletion for a prefix",
      .hint = NULL,
      .func = &complete_command,
  };
  ESP_ERROR_CHECK(esp_console_cmd_register(&cmd));
}

static esp_console_repl_t *s_repl = NULL;

static void console_start(void) {
  esp_console_repl_t *repl = NULL;
  esp_console_repl_config_t repl_config = ESP_CONSOLE_REPL_CONFIG_DEFAULT();
  repl_config.task_stack_size = 6144;    // cJSON parse and print
  repl_config.max_cmdline_length = 2048; // Escaped JSON save command

  // ESP-IDF leaks memory each time creating the REPL fails, so wait until its task
  // stack and the driver's buffers fit. console_poll_usb() keeps trying.
  static bool low_memory = false;
  const size_t largest = heap_caps_get_largest_free_block(MALLOC_CAP_INTERNAL | MALLOC_CAP_8BIT);
  if (largest < repl_config.task_stack_size + 3072) {
    if (!low_memory) {
      ESP_LOGW(TAG, "Console waiting for memory (largest free block: %u)", (unsigned)largest);
    }
    low_memory = true;
    return;
  }
  low_memory = false;
  ESP_LOGI(TAG, "Initializing console");

  /* Prompt to be printed before each line.
   * This can be customized, made dynamic, etc.
   */
  repl_config.prompt = PROMPT_STR ">";
  /* Register commands */
  esp_console_register_help_command();
  register_version_command();
  register_diagnostics_command();
#if TEST_MODE
  register_render_stats_command();
#endif
  register_reboot_command();
  register_shutdown_command();
  register_erase_command();
  register_get_settings_command();
  register_save_settings_command();
  register_crash_command();
  register_coredump_info_command();
  register_coredump_print_command();
  register_coredump_erase_command();
  register_complete_command();
  game_store_register_console();

#if defined(CONFIG_ESP_CONSOLE_UART_DEFAULT) || defined(CONFIG_ESP_CONSOLE_UART_CUSTOM)
  esp_console_dev_uart_config_t hw_config = ESP_CONSOLE_DEV_UART_CONFIG_DEFAULT();
  esp_err_t err = esp_console_new_repl_uart(&hw_config, &repl_config, &repl);

#elif defined(CONFIG_ESP_CONSOLE_USB_CDC)
  esp_console_dev_usb_cdc_config_t hw_config = ESP_CONSOLE_DEV_CDC_CONFIG_DEFAULT();
  esp_err_t err = esp_console_new_repl_usb_cdc(&hw_config, &repl_config, &repl);

#elif defined(CONFIG_ESP_CONSOLE_USB_SERIAL_JTAG)
  esp_console_dev_usb_serial_jtag_config_t hw_config = ESP_CONSOLE_DEV_USB_SERIAL_JTAG_CONFIG_DEFAULT();
  esp_err_t err = esp_console_new_repl_usb_serial_jtag(&hw_config, &repl_config, &repl);

#else
  #error Unsupported console type
#endif

  if (err != ESP_OK) {
    esp_console_deinit();
#if defined(CONFIG_ESP_CONSOLE_USB_SERIAL_JTAG)
    // ESP-IDF leaves its USB driver installed when it cannot create the REPL task.
    // Every retry from console_poll_usb() would then fail, even with enough memory.
    if (usb_serial_jtag_is_driver_installed()) {
      esp_stdio_uninstall_io_driver();
    }
#endif
    ESP_LOGE(TAG, "Failed to initialize console REPL (err: %s). Insufficient memory?", esp_err_to_name(err));
    return;
  }

  linenoiseSetCompletionCallback(esp_console_get_completion);
  linenoiseSetHintsCallback((linenoiseHintsCallback *)esp_console_get_hint);
  linenoiseSetFreeHintsCallback(free);

  err = esp_console_start_repl(repl);
  if (err != ESP_OK) {
    repl->del(repl);
    ESP_LOGE(TAG, "Failed to start console REPL (err: %s).", esp_err_to_name(err));
    return;
  }
  s_repl = repl;
  ESP_LOGI(TAG, "Console initialized");
}

static void console_stop(void) {
  if (!s_repl) {
    return;
  }
  // Tears down the REPL task, the command list and the USB driver, and puts the VFS back in
  // non-blocking mode so ESP_LOG keeps working without the console.
  // Calling s_repl->del() directly hangs: only a reference to esp_console_stop_repl() links the
  // ESP-IDF code that wakes the REPL task out of its blocking read.
  esp_err_t err = esp_console_stop_repl(s_repl);
  s_repl = NULL;
  ESP_LOGI(TAG, "Console stopped (err: %s)", esp_err_to_name(err));
}

// The REPL is worth its internal RAM only while something is listening. SOF packets come
// from a real host, so a charger or power bank reads as disconnected.
void console_poll_usb(void) {
#if defined(CONFIG_ESP_CONSOLE_USB_SERIAL_JTAG)
  static int agree = 0;
  bool connected = usb_serial_jtag_is_connected();
  if (connected == (s_repl != NULL)) {
    agree = 0;
    return;
  }
  // Debounced, so a cable settling does not install and uninstall the driver
  if (++agree < 4) {
    return;
  }
  agree = 0;
  if (connected) {
    console_start();
  }
  else {
    console_stop();
  }
#endif
}

void console_init() {
#if defined(CONFIG_ESP_CONSOLE_USB_SERIAL_JTAG)
  // Straight to console_start, not through the debounce - at boot there is nothing to settle
  if (usb_serial_jtag_is_connected()) {
    console_start();
  }
  else {
    ESP_LOGI(TAG, "No USB host attached; console deferred");
  }
#else
  console_start();
#endif
}
