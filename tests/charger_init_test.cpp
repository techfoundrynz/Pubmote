// Charger start-up when I2C transfers fail. The dispatcher, chip driver and I2C
// handle cache are production code; the IDF bus and XPowersLib are faked.
#include <cassert>
#include <cstddef>
#include <cstdint>
#include <string>
#include <vector>
#define ESP_LOGI(...) ((void)0)
#define ESP_LOGW(...) ((void)0)
#define ESP_LOGE(...) ((void)0)
#define pdMS_TO_TICKS(ms) (ms)
#define portMAX_DELAY 0
#define I2C_ADDR_BIT_LEN_7 0
#define I2C_SCL_FREQ_HZ 100000
#define MIN_BATTERY_VOLTAGE 3000
#define SY6970_ADDR 0x6A
#define SY6970_DPDM_DETECT 0
#define SY6970_IR_COMP_MOHM 0
#define SY6970_IR_COMP_CLAMP_MV 0
#define AXP2101_ADDR 0x34
using esp_err_t = int;
constexpr esp_err_t ESP_OK = 0, ESP_FAIL = -1, ESP_ERR_INVALID_ARG = 0x102, ESP_ERR_INVALID_STATE = 0x103,
                    ESP_ERR_INVALID_RESPONSE = 0x108;

static int failures_left, transfers, devices_added, delays, delayed_ms;
static uint8_t chip_id;
static std::vector<std::string> setup; // Every configuration step or register write, in order.

struct i2c_device_config_t {
  int dev_addr_length, device_address, scl_speed_hz;
};
using i2c_master_dev_handle_t = int *;
static int bus, device;
static int *i2c_bus_handle = &bus;
using StaticSemaphore_t = int;
using SemaphoreHandle_t = int;
static void xSemaphoreTake(int, int) {
}
static void xSemaphoreGive(int) {
}
static esp_err_t i2c_master_bus_add_device(int *, const i2c_device_config_t *, i2c_master_dev_handle_t *handle) {
  ++devices_added;
  *handle = &device;
  return ESP_OK;
}
static esp_err_t i2c_master_transmit_receive(i2c_master_dev_handle_t handle, const uint8_t *, size_t, uint8_t *data,
                                             size_t, int) {
  assert(handle == &device);
  ++transfers;
  if (failures_left > 0) {
    --failures_left;
    return ESP_ERR_INVALID_RESPONSE;
  }
  *data = chip_id;
  return ESP_OK;
}
static const char *esp_err_to_name(esp_err_t) {
  return "";
}
#include "i2c_handles.inc"
#include "i2c_read.inc"
static esp_err_t i2c_write(uint8_t, uint8_t reg, uint8_t *, size_t, int) {
  setup.push_back("write " + std::to_string(reg));
  return ESP_OK;
}
static void vTaskDelay(int ms) {
  assert(setup.empty()); // A failed attempt must not leave the charger half configured.
  ++delays;
  delayed_ms += ms;
}

// begin() follows XPowersCommon: it checks the chip ID, and is repeatable.
struct FakePmu {
  using Callback = int (*)(uint8_t, uint8_t, uint8_t *, uint8_t);
  Callback read = nullptr, write = nullptr;
  uint8_t address = 0, id_register = 0, id_mask = 0, expected_id = 0;
  bool begin(uint8_t new_address, Callback new_read, Callback new_write) {
    address = new_address;
    read = new_read;
    write = new_write;
    return uint8_t(readRegister(id_register) & id_mask) == expected_id;
  }
  int readRegister(uint8_t reg) {
    uint8_t value = 0;
    return read(address, reg, &value, 1) == -1 ? -1 : value;
  }
  int writeRegister(uint8_t reg, uint8_t value) {
    return write(address, reg, &value, 1);
  }
#define STEP(name)                                                                                                     \
  void name(int = 0) {                                                                                                 \
    setup.push_back(#name);                                                                                            \
  }
  STEP(init)
  STEP(enableWatchdog)
  STEP(setSysPowerDownVoltage)
  STEP(disableOTG)
  STEP(enableAutoDetectionDPDM)
  STEP(disableAutoDetectionDPDM)
  STEP(setInputCurrentLimit)
  STEP(setChargeTargetVoltage)
  STEP(setPrechargeCurr)
  STEP(setChargerConstantCurr)
  STEP(disableHVDCP)
  STEP(enableMeasure)
  STEP(enableCharge)
};

#if PMU_SY6970
struct PowersSY6970 {
  static constexpr int TIMER_OUT_40SEC = 0;
};
static FakePmu PPM;
static FakePmu &pmu = PPM;
constexpr uint8_t GOOD_ID = 0x00, BAD_ID = 0x03;
  #include "sy6970_init.inc"
#elif PMU_AXP2101
constexpr int XPOWERS_AXP2101_CHG_VOL_4V2 = 0, XPOWERS_AXP2101_CHG_CUR_1000MA = 0;
static FakePmu PMU;
static FakePmu &pmu = PMU;
constexpr uint8_t GOOD_ID = 0x4A, BAD_ID = 0x00;
  #include "axp2101_init.inc"
#else
static esp_err_t adc_result;
static int adc_inits;
static esp_err_t adc_charge_driver_init() {
  ++adc_inits;
  return adc_result;
}
#endif
#include "charge_driver_init.inc"

#if PMU_SY6970 || PMU_AXP2101
static esp_err_t start(int failures, uint8_t id = GOOD_ID) {
  // Fresh boot: new handle cache and library object.
  device_cache_count = 0;
  pmu = {};
  #if PMU_SY6970
  pmu.id_register = 0x14;
  pmu.id_mask = 0x03;
  #else
  pmu.id_register = 0x03;
  pmu.id_mask = 0xFF;
  #endif
  pmu.expected_id = GOOD_ID;
  failures_left = failures;
  chip_id = id;
  transfers = devices_added = delays = delayed_ms = 0;
  setup.clear();
  return charge_driver_init();
}

int main() {
  // A healthy charger starts at once, with no added delay.
  assert(start(0) == ESP_OK);
  assert(delays == 0 && devices_added == 1);
  const std::vector<std::string> clean_setup = setup;
  const int clean_transfers = transfers;
  assert(!clean_setup.empty());

  // Failures followed by success configure the charger exactly once.
  for (int failures = 1; failures <= 2; ++failures) {
    assert(start(failures) == ESP_OK);
    assert(setup == clean_setup);
    assert(transfers == clean_transfers + failures);
    assert(delays == failures && delayed_ms == 10 * failures);
    assert(devices_added == 1); // The bus device is reused, not added again.
  }

  // A dead bus or a wrong chip ID gives up after three attempts, still
  // reporting an error so that power_management_init restarts the remote.
  assert(start(1000) == ESP_FAIL);
  assert(transfers == 3 && delays == 2 && delayed_ms == 20);
  assert(devices_added == 1 && setup.empty());
  assert(start(0, BAD_ID) == ESP_FAIL);
  assert(transfers == 3 && delays == 2 && setup.empty());
}
#else
int main() {
  // Boards that measure the battery with the ADC have no bus to retry.
  adc_result = ESP_OK;
  assert(charge_driver_init() == ESP_OK && adc_inits == 1);
  adc_result = ESP_FAIL;
  assert(charge_driver_init() == ESP_FAIL && adc_inits == 2 && delays == 0);
}
#endif
