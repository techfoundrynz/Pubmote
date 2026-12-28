// Runs commands through the settings console of the C++ firmware, with the stubs of tests/settings_console_test.c.
// For each line of the input: `> ` and the line, the reply, the exit code and the values after it.
#define main settings_console_test_main
#include "../../../tests/settings_console_test.c"
#undef main

int main(void) {
  char *full[] = {"settings"};
  console_get_settings(1, full);
  char line[8192];
  while (fgets(line, sizeof(line), stdin)) {
    line[strcspn(line, "\r\n")] = 0;
    printf("> %s\n", line);
    char *args[31];
    int count = (int)esp_console_split_argv(line, args, 31);
    int result = strcmp(args[0], "settings") ? console_save_settings(count, args) : console_get_settings(count, args);
    char *state = cJSON_PrintUnformatted(settings_describe_json());
    printf("%d %d %d %s\n", result, refreshes, timer_resets, strstr(state, "\"values\""));
    free(state);
  }
  return 0;
}
