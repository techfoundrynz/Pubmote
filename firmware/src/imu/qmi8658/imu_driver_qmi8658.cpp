#include "config.h"

#if IMU_QMI8658

  #include "esp_err.h"
  #include "esp_log.h"
  #include "imu/imu_datatypes.h"
  #include "imu_driver_qmi8658.hpp"
  #include "remote/i2c.h"
  #include "sensor/imu/qmi8658/SensorQMI8658.hpp"
  #include "sensor/imu/qmi8658/SensorQMI8658_Reg.hpp"
  #include <driver/gpio.h>

static const char *TAG = "PUBREMOTE-IMU_DRIVER_QMI8658";

// QMI8658 I2C address is either 0x6A or 0x6B depending on the state of the SA0 pin

// Adds the two things SensorLib has no public function for
class Qmi8658 : public SensorQMI8658 {
public:
  using SensorQMI8658::STATUS_TAP_EVENT;
  using SensorQMI8658::STATUS_WOM_EVENT;

  uint8_t getMotionStatus() {
    return readReg(QMI8658Regs::REG_STATUS1);
  }

  // The sensor ignores a reset while it is suspended, and the library then sees the
  // result of the previous reset. Without this the IMU stays off after deep sleep.
  bool reset() override {
    return setOperationMode(OperationMode::NORMAL) && SensorQMI8658::reset();
  }

  // The sensor stays powered in deep sleep. If the I2C pull-ups are on a switched
  // rail, its internal 200k SDA/SCL pull-ups back-feed that rail. Must be called
  // before suspending; undone by the reset in begin().
  bool disableI2cPullups() {
    return writeReg(QMI8658Regs::REG_CAL1_L, 0x08) == 0 && writeCommand(QMI8658Regs::CTRL_CMD_SET_RPU, 50) == 0;
  }
};

static Qmi8658 imu;
static bool imu_initialized = false;

static bool qmi8658_write_reg(uint8_t device_addr, uint8_t reg_addr, const uint8_t *data, size_t len) {
  esp_err_t result = i2c_write(device_addr, reg_addr, (uint8_t *)data, len, 500);
  return (result == ESP_OK);
}

static bool qmi8658_read_reg(uint8_t device_addr, uint8_t reg_addr, uint8_t *data, size_t len) {
  esp_err_t result = i2c_read(device_addr, reg_addr, data, len, 500);
  return (result == ESP_OK);
}

static bool qmi8658_reg_cb(uint8_t addr, uint8_t reg, uint8_t *buf, size_t len, bool writeReg, bool isWrite) {
  if (isWrite) {
    return qmi8658_write_reg(addr, reg, buf, len);
  }
  else {
    return qmi8658_read_reg(addr, reg, buf, len);
  }
}

static uint32_t hal_callback(SensorCommCustomHal::Operation op, void *param1, void *param2) {
  switch (op) {
  case SensorCommCustomHal::OP_PINMODE: {
    uint8_t pin = reinterpret_cast<uintptr_t>(param1);
    uint8_t mode = reinterpret_cast<uintptr_t>(param2);

    // Convert Arduino pin modes to ESP-IDF GPIO modes
    gpio_mode_t gpio_mode;
    switch (mode) {
    case 0: // INPUT
      gpio_mode = GPIO_MODE_INPUT;
      gpio_set_direction((gpio_num_t)pin, gpio_mode);
      gpio_set_pull_mode((gpio_num_t)pin, GPIO_PULLUP_ONLY);
      break;
    case 1: // OUTPUT
      gpio_mode = GPIO_MODE_OUTPUT;
      gpio_set_direction((gpio_num_t)pin, gpio_mode);
      break;
    case 2: // INPUT_PULLUP
      gpio_mode = GPIO_MODE_INPUT;
      gpio_set_direction((gpio_num_t)pin, gpio_mode);
      gpio_set_pull_mode((gpio_num_t)pin, GPIO_PULLUP_ONLY);
      break;
    default:
      gpio_mode = GPIO_MODE_INPUT;
      gpio_set_direction((gpio_num_t)pin, gpio_mode);
      break;
    }
    break;
  }

  case SensorCommCustomHal::OP_DIGITALWRITE: {
    uint8_t pin = reinterpret_cast<uintptr_t>(param1);
    uint8_t level = reinterpret_cast<uintptr_t>(param2);
    gpio_set_level((gpio_num_t)pin, level);
    break;
  }

  case SensorCommCustomHal::OP_DIGITALREAD: {
    uint8_t pin = reinterpret_cast<uintptr_t>(param1);
    return gpio_get_level((gpio_num_t)pin);
  }

  case SensorCommCustomHal::OP_MILLIS:
    return (uint32_t)(esp_timer_get_time() / 1000);

  case SensorCommCustomHal::OP_DELAY: {
    if (param1) {
      uint32_t ms = reinterpret_cast<uintptr_t>(param1);
      vTaskDelay(pdMS_TO_TICKS(ms));
    }
    break;
  }

  case SensorCommCustomHal::OP_DELAYMICROSECONDS: {
    uint32_t us = reinterpret_cast<uintptr_t>(param1);
    esp_rom_delay_us(us);
    break;
  }

  default:
    break;
  }
  return 0;
}

static esp_err_t qmi8658_init() {
  #ifdef IMU_EN
  // Enable pin configuration
  gpio_reset_pin((gpio_num_t)IMU_EN);
  gpio_set_direction((gpio_num_t)IMU_EN, GPIO_MODE_OUTPUT);
  gpio_set_level((gpio_num_t)IMU_EN, 1); // Activate IMU enable pin
  ESP_LOGI(TAG, "IMU enable pin configured and activated");

  // Small delay to allow power stabilization
  vTaskDelay(pdMS_TO_TICKS(50));
  #endif

  // begin QMI8658 sensor
  bool success = imu.begin(COMM_I2C, qmi8658_reg_cb, hal_callback, QMI8658_ADDR);
  if (!success) {
    uint8_t fallback_addr = (QMI8658_ADDR == 0x6A) ? 0x6B : 0x6A;
    ESP_LOGW(TAG, "Failed to initialize QMI8658 at 0x%02X, trying fallback at 0x%02X...", QMI8658_ADDR, fallback_addr);
    success = imu.begin(COMM_I2C, qmi8658_reg_cb, hal_callback, fallback_addr);
  }
  if (!success) {
    ESP_LOGE(TAG, "Failed to initialize QMI8658 sensor at both addresses (0x6A/0x6B)");
    return ESP_FAIL;
  }
  ESP_LOGI(TAG, "QMI8658 I2C communication established. Device ID: 0x%02X", imu.getChipID());

  // Configure accelerometer. The rates are plain numbers because SensorLib 0.5.2
  // turns its ODR_224Hz enum into 448Hz.
  if (!imu.configAccel(SensorQMI8658::AccelRange::FS_4G, 224.0f)) {
    ESP_LOGE(TAG, "Failed to configure accelerometer");
    return ESP_FAIL;
  }
  success = imu.enableAccel();
  if (!success) {
    ESP_LOGE(TAG, "Failed to enable accelerometer");
    return ESP_FAIL;
  }
  ESP_LOGI(TAG, "Accelerometer configured and enabled");

  // Configure gyroscope
  if (!imu.configGyro(SensorQMI8658::GyroRange::FS_512DPS, 224.0f)) {
    ESP_LOGE(TAG, "Failed to configure gyroscope");
    return ESP_FAIL;
  }
  success = imu.enableGyro();
  if (!success) {
    ESP_LOGE(TAG, "Failed to enable gyroscope");
    return ESP_FAIL;
  }
  ESP_LOGI(TAG, "Gyroscope configured and enabled");

  // Skip Wake-On-Motion configuration to avoid co-processor timeouts and reset issues
  ESP_LOGW(TAG, "Skipping QMI8658 Wake-On-Motion configuration to prevent reset timeout bugs");

  // Configure tap detection
  if (!imu.configTap(SensorQMI8658::TapPriority::X_GT_Y_GT_Z, 15, 40, 200, 0.6f, 0.25f)) {
    ESP_LOGE(TAG, "Failed to configure tap detection");
  }
  else {
    bool enabled = imu.enableTap(SensorQMI8658::IntPin::PIN1);
    if (!enabled) {
      ESP_LOGE(TAG, "Failed to enable tap detection");
    }
    else {
      ESP_LOGI(TAG, "Tap detection configured and enabled on INT1");
    }
  }

  return ESP_OK;
}

bool qmi8658_is_active() {
  // Simple check - return true if driver is initialized
  // Without access to hardware status, we can't determine actual playing state
  return imu_initialized;
}

void qmi8658_get_data(imu_data_t *data) {
  if (data == nullptr) {
    ESP_LOGE(TAG, "Invalid data pointer");
    return;
  }
  *data = {};
  if (!imu_initialized) {
    static uint32_t last_warn_time = 0;
    uint32_t now = (uint32_t)(esp_timer_get_time() / 1000);
    if (now - last_warn_time > 5000) {
      last_warn_time = now;
      ESP_LOGW(TAG, "IMU not initialized");
    }
    return;
  }

  uint8_t status = imu.getMotionStatus();

  if (status & Qmi8658::STATUS_TAP_EVENT) {
    SensorQMI8658::TapEvent tap = imu.getTapStatus();
    if (tap == SensorQMI8658::TapEvent::SINGLE) {
      data->event = IMU_EVENT_TAP;
    }
    else if (tap == SensorQMI8658::TapEvent::DOUBLE) {
      data->event = IMU_EVENT_DOUBLE_TAP;
    }
  }
  else if (status & Qmi8658::STATUS_WOM_EVENT) {
    data->event = IMU_EVENT_WOM_MOTION;
  }

  // Scale the raw readings: readAccel() returns m/s2 and also reads the temperature
  int16_t x = 0, y = 0, z = 0;
  data->accel_valid = imu.readAccelRaw(x, y, z);
  if (data->accel_valid) {
    const float scale = imu.getAccelScale(); // g
    data->accel_x = x * scale;
    data->accel_y = y * scale;
    data->accel_z = z * scale;
  }
  data->gyro_valid = imu.readGyroRaw(x, y, z);
  if (data->gyro_valid) {
    const float scale = imu.getGyroScale(); // deg/s
    data->gyro_x = x * scale;
    data->gyro_y = y * scale;
    data->gyro_z = z * scale;
  }
}

esp_err_t qmi8658_imu_driver_init() {
  ESP_LOGI(TAG, "Initializing QMI8658 IMU driver");

  esp_err_t ret = qmi8658_init();
  if (ret != ESP_OK) {
    ESP_LOGE(TAG, "QMI8658 initialization failed");
    imu_initialized = false;
    return ret;
  }

  imu_initialized = true;

  ESP_LOGI(TAG, "QMI8658 IMU driver initialized successfully");
  return ESP_OK;
}

void qmi8658_imu_driver_deinit() {
  if (!imu_initialized) {
    ESP_LOGI(TAG, "QMI8658 IMU driver not initialized, skipping deinit");
    return;
  }
  ESP_LOGI(TAG, "Deinitializing QMI8658 IMU driver");

  if (!imu.disableI2cPullups()) {
    ESP_LOGE(TAG, "Failed to disable QMI8658 I2C pull-ups");
  }
  if (!imu.setOperationMode(OperationMode::SUSPEND)) {
    ESP_LOGE(TAG, "Failed to power down QMI8658");
  }
  imu_initialized = false;

  #ifdef IMU_EN
  gpio_set_level((gpio_num_t)IMU_EN, 0); // Disable IMU
  #endif

  ESP_LOGI(TAG, "QMI8658 IMU driver deinitialized");
}

#endif
