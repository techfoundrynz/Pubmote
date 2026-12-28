// Runs scripts against the settings code of the C++ firmware on the original ESP-IDF NVS library. Takes the
// commands of nvs_ref.cpp and the `s_` commands below. Each `s_` answer has the error code, the calls to other
// modules, the CRC32 of the log, the settings state, the flash operation count and the CRC32 of the partition.
#define main nvs_main
#include "../nvs_ref/nvs_ref.cpp"
#undef main
#include "ref.h"
#include <stdarg.h>
extern "C" {
#include "remote/settings_state.h"
#include "remote/settings_store.h"
#include "input_settings.h"
#include "settings.h"
int settings_save_device_preferences(void) { return ESP_OK; }
int settings_save_string(const char *, const char *) { return ESP_OK; }
static std::string logs, calls;
static bool show_log;
void ref_log(char level, const char *tag, const char *format, ...) {
  char text[600];
  va_list args;
  va_start(args, format);
  vsnprintf(text, sizeof(text), format, args);
  va_end(args);
  std::string line = std::string(1, level) + " " + tag + ": " + text + "\n";
  if (show_log)
    fputs(line.c_str(), stderr);
  logs += line;
}
void ref_call(const char *name, int value) {
  calls += std::string(name) + "=" + std::to_string(value) + ";";
}
bool is_same_mac(const uint8_t *a, const uint8_t *b) {
  return !memcmp(a, b, 6);
}
const char *esp_err_to_name(esp_err_t err) {
  switch (err) {
#define NAME(x) case x: return #x;
    NAME(ESP_OK) NAME(ESP_ERR_INVALID_ARG) NAME(ESP_ERR_INVALID_SIZE) NAME(ESP_ERR_NVS_NOT_FOUND)
    NAME(ESP_ERR_NVS_NOT_INITIALIZED) NAME(ESP_ERR_NVS_INVALID_LENGTH) NAME(ESP_ERR_NVS_NOT_ENOUGH_SPACE)
    NAME(ESP_ERR_NVS_KEY_TOO_LONG) NAME(ESP_ERR_NVS_REMOVE_FAILED) NAME(ESP_ERR_FLASH_OP_FAIL)
    NAME(ESP_ERR_NVS_INVALID_STATE)
  }
  printf("no name for %x\n", err);
  exit(5);
}
}

static std::string f(float v) {
  char text[20];
  uint32_t bits;
  memcpy(&bits, &v, 4);
  snprintf(text, sizeof(text), "%08x", bits);
  return text;
}
static std::string state_text() {
  SettingsSnapshot s = settings_snapshot();
  std::string out;
  auto n = [&](long long v) { out += std::to_string(v) + ","; };
  auto &d = s.device;
  n(d.bl_level), n(d.screen_rotation), n(d.auto_off_time), n(d.temp_units), n(d.distance_units), n(d.startup_sound);
  n(d.theme_color), n(d.battery_display), n(d.secondary_stat_display), n(d.pocket_mode), n(d.double_press_action);
  n(d.dimming_mode), n(d.led_mode);
  out += "/";
  n(s.pins.js_x_gpio), n(s.pins.js_y_gpio), n(s.pins.btn1_gpio), n(s.pins.btn1_active_level);
  out += "/";
  auto &c = s.calibration;
  n(c.x_min), n(c.x_max), n(c.y_min), n(c.y_max), n(c.x_center), n(c.y_center), n(c.deadband), n(c.invert_y);
  n(c.invert_x), out += f(c.expo) + "/";
  auto &i = s.imu;
  out += f(i.accel_x_offset) + f(i.accel_y_offset) + f(i.accel_z_offset);
  n(i.invert_x), n(i.invert_y), n(i.invert_z), n(i.swap_xy);
  out += "/";
  auto &p = s.pairing;
  auto mac = [&](const uint8_t *m) {
    char text[16];
    snprintf(text, sizeof(text), "%02x%02x%02x%02x%02x%02x,", m[0], m[1], m[2], m[3], m[4], m[5]);
    out += text;
  };
  n(p.secret_code), mac(p.remote_addr), n(p.channel), n(p.device_count), n(p.default_index);
  for (auto &e : p.devices)
    mac(e.mac), n(e.channel), n(e.secret_code), n(e.vehicle_type);
  return out;
}

int main(int argc, char **argv) {
  show_log = argc > 1;
  memset(flash_image, 0xff, SIZE);
  std::string line;
  char buffer[600];
  while (fgets(buffer, sizeof(buffer), stdin)) {
    if (strncmp(buffer, "s_", 2)) { // One line for nvs_ref.
      FILE *in = fopen("nvs_line.tmp", "w+");
      fputs(buffer, in);
      rewind(in);
      nvs_input = in;
      nvs_main();
      fclose(in);
      continue;
    }
    char c[20] = "";
    double a[8] = {0};
    char word[100] = "";
    sscanf(buffer, "%19s %99s", c, word);
    sscanf(buffer, "%*s %lf %lf %lf %lf %lf %lf %lf %lf", a, a + 1, a + 2, a + 3, a + 4, a + 5, a + 6, a + 7);
    std::string cmd = c, out = "-";
    logs.clear(), calls.clear();
    int err = 0;
    auto device = [](unsigned i) {
      PairedDevice d = {};
      memset(d.mac, i, 6);
      d.channel = uint8_t(i * 37), d.secret_code = i * 0x01020304u, d.vehicle_type = uint8_t(i % 5);
      return d;
    };
    if (cmd == "s_init") {
      err = settings_init();
    } else if (cmd == "s_ssid") {
      const char *v = get_wifi_ssid();
      out = v ? v : "";
    } else if (cmd == "s_password") {
      const char *v = get_wifi_password();
      out = v ? v : "";
    } else if (cmd == "s_pair") { // number: a new or known active peer
      PairedDevice d = device(unsigned(a[0]));
      settings_set_peer(d.mac, d.channel);
      settings_set_pairing_secret(d.secret_code);
      err = save_pairing_data();
    } else if (cmd == "s_store") { // first number: a `paired_devices` record, without changing the RAM
      PairedDevice d[MAX_PAIRED_DEVICES];
      memset(d, 0, sizeof(d));
      for (int i = 0; i < MAX_PAIRED_DEVICES; i++) {
        PairedDevice v = device(unsigned(a[0]) + i);
        memcpy(d[i].mac, v.mac, 6);
        d[i].channel = v.channel, d[i].secret_code = v.secret_code, d[i].vehicle_type = v.vehicle_type;
      }
      err = nvs_write_blob("paired_devices", d, sizeof(d));
    } else if (cmd == "s_active") {
      out = std::to_string(set_active_paired_device(uint8_t(a[0])));
    } else if (cmd == "s_delete") {
      out = std::to_string(delete_paired_device_index(uint8_t(a[0])));
    } else if (cmd == "s_replace") { // first number, count, default index
      PairedDevice d[8];
      for (int i = 0; i < 8; i++)
        d[i] = device(unsigned(a[0]) + i);
      err = settings_replace_pairing(d, uint8_t(a[1]), int8_t(a[2]));
    } else if (cmd == "s_secret") {
      out = std::to_string(set_current_default_device_secret(uint32_t(a[0])));
    } else if (cmd == "s_mode") {
      out = std::to_string(settings_get_board_comms_mode(int8_t(a[0]))) + std::to_string(settings_get_active_comms_mode());
    } else if (cmd == "s_paired") {
      PairedDevice d = device(unsigned(a[0]));
      out = std::to_string(is_paired_mac(d.mac));
    } else if (cmd == "s_calibrate") {
      CalibrationSettings k = settings_get_calibration();
      k.x_min = uint16_t(a[0]), k.x_max = uint16_t(a[1]), k.y_center = uint16_t(a[2]), k.deadband = uint16_t(a[3]);
      k.expo = float(a[4]), k.invert_x = a[5] != 0, k.invert_y = a[6] != 0;
      out = std::to_string(settings_set_calibration(&k));
      err = save_input_calibration();
    } else if (cmd == "s_pins") {
      InputPinSettings p = {int8_t(a[0]), int8_t(a[1]), int8_t(a[2]), uint8_t(a[3])};
      CalibrationSettings k = settings_get_calibration();
      out = std::to_string(settings_calibration_needed(&p, &k));
      err = settings_store_input_state(&p, &k);
      settings_publish_input(&p, &k);
    } else if (cmd == "s_reset_axis") {
      reset_axis_calibration(a[0] != 0, a[1] != 0);
    } else if (cmd == "s_imu") {
      ImuCalibrationSettings i = {float(a[0]), float(a[1]), float(a[2]), a[3] != 0, a[4] != 0, a[5] != 0, a[6] != 0};
      settings_apply_imu_calibration(&i);
    } else if (cmd == "s_auto_off") {
      out = std::to_string(get_auto_off_ms()) + "," + std::to_string(is_pocket_mode_enabled());
    } else if (cmd == "s_restart") { // The RAM state is lost, but not the flash.
      SettingsSnapshot zero = {};
      settings_state_init(&zero);
      nvs_flash_deinit();
      cut_after = -1, dead = false;
      err = settings_init();
    } else {
      return 3;
    }
    printf("%x %s %s %08x %s %u %08x\n", err, out.empty() ? "''" : out.c_str(), calls.empty() ? "-" : calls.c_str(),
           crc(logs.data(), logs.size()), state_text().c_str(), ops, crc(flash_image, SIZE));
    fflush(stdout);
  }
}
