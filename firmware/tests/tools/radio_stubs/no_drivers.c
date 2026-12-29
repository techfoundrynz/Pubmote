// comms.c needs the drivers to link. The codec program never calls them.
#include "../../../../firmware/modules/transport/src/comms_driver.h"
const CommsDriver espnow_driver, ble_driver;
esp_err_t espnow_prepare_wifi(void) {
  return ESP_OK;
}
