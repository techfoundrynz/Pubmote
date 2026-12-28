// Runs the C transmitter, receiver and connection tasks against a simulated
// board and prints what happens. See radio_golden.py for the build.
//
// The tasks are fibers on a clock with 1 ms ticks. They start at different
// ticks (receiver 0, transmitter 1, connection 2) and all their periods are
// multiples of 5 ms, so two of them never run in the same tick. Events come at
// tick 3 of 5. So the result does not depend on the order within a tick.
//
// Lines of a scenario: `S` its settings, `e` an event (input), `r` a radio call,
// `l` a log line, `f` the state at the end. `x 7` after a send: the same packet
// was sent 7 more times, every 20 ms. Events: R packet, I input, W input goes to
// the board, C connect, D disconnect, P pairing screen, E result of sends, K send
// callback, T duration of sends, G connection state, B telemetry.
#include "../../../firmware/modules/transport/src/comms_driver.h"
#include "connection.h"
#include "receiver.h"
#include "remote/input_types.h"
#include "remote/settings_state.h"
#include "remote/stats.h"
#include "settings.h"
#include "sim.h"
#include "transmitter.h"
#include "ui/pairing_feedback.h"
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#define WIN32_LEAN_AND_MEAN
#include <windows.h>

static uint32_t seed;
static uint32_t rnd(void) {
  seed ^= seed << 13;
  seed ^= seed >> 17;
  seed ^= seed << 5;
  return seed;
}
static uint32_t below(uint32_t n) {
  return (rnd() >> 4) % n;
}
static bool chance(uint32_t percent) {
  return below(100) < percent;
}

// ---- Output
typedef struct {
  char *text;
  size_t used, size;
} Text;
static Text radio_text, log_text, event_text;
static void add(Text *t, const char *format, ...) {
  va_list args;
  if (t->size - t->used < 4096)
    t->text = realloc(t->text, t->size = t->size * 2 + 65536);
  va_start(args, format);
  t->used += vsnprintf(t->text + t->used, 4096, format, args);
  va_end(args);
}
static void add_hex(Text *t, const uint8_t *p, size_t n) {
  if (!n)
    add(t, ".");
  for (size_t i = 0; i < n; ++i)
    add(t, "%02x", p[i]);
}
static int64_t now;
static char last_send[700];
static int64_t last_send_at;
static int repeats;
static void end_run(void) {
  if (repeats)
    add(&radio_text, "x %d\n", repeats);
  repeats = 0;
  last_send[0] = 0;
}
static void radio_line(const char *format, ...) {
  char line[700];
  va_list args;
  va_start(args, format);
  vsnprintf(line, sizeof(line), format, args);
  va_end(args);
  bool send = line[0] == 's';
  if (send && !strcmp(line, last_send) && now == last_send_at + 20) {
    ++repeats;
    last_send_at = now;
    return;
  }
  end_run();
  add(&radio_text, "r %lld %s\n", now, line);
  if (send) {
    strcpy(last_send, line);
    last_send_at = now;
  }
}

// ---- Tasks
struct Task {
  void *fiber;
  void (*body)(void *);
  int64_t wake;
  bool done;
  int resets;
};
static struct Task tasks[3], *current;
static int task_count;
static void *main_fiber;
static void WINAPI fiber_main(void *arg) {
  struct Task *task = arg;
  task->body(NULL);
}
BaseType_t xTaskCreatePinnedToCore(void (*body)(void *), const char *name, uint32_t stack, void *arg, unsigned priority,
                                   TaskHandle_t *handle, int core) {
  if (priority != 20 || core != 0)
    abort();
  struct Task *task = &tasks[task_count++];
  *task = (struct Task){.body = body, .wake = now};
  task->fiber = CreateFiber(1 << 20, fiber_main, task);
  *handle = task;
  return pdPASS;
}
void vTaskDelay(int64_t ticks) {
  current->wake = now + ticks;
  SwitchToFiber(main_fiber);
}
void vTaskDelete(TaskHandle_t task) {
  current->done = true;
  SwitchToFiber(main_fiber);
}
esp_err_t esp_task_wdt_add(TaskHandle_t task) {
  return ESP_OK;
}
esp_err_t esp_task_wdt_reset(void) {
  ++current->resets;
  return ESP_OK;
}
esp_err_t esp_task_wdt_delete(TaskHandle_t task) {
  return ESP_OK;
}
static void run_tasks(void) {
  for (int i = 0; i < task_count; ++i) {
    if (!tasks[i].done && tasks[i].wake <= now) {
      current = &tasks[i];
      SwitchToFiber(tasks[i].fiber);
      current = NULL;
    }
  }
}
int64_t esp_timer_get_time(void) {
  return now * 1000;
}
void sim_check(esp_err_t err) {
  if (err)
    abort();
}
void sim_log(char level, const char *tag, const char *format, ...) {
  char line[400];
  va_list args;
  va_start(args, format);
  vsnprintf(line, sizeof(line), format, args);
  va_end(args);
  add(&log_text, "l %lld %c %s: %s\n", now, level, tag, line);
}
const char *esp_err_to_name(esp_err_t err) {
  return "error";
}

// ---- Queue and mutex. Nothing waits here: the fibers never hold a lock over a delay.
struct Queue {
  unsigned length, size, count;
  char *items;
};
QueueHandle_t xQueueCreate(unsigned length, unsigned size) {
  QueueHandle_t q = calloc(1, sizeof(*q));
  *q = (struct Queue){length, size, 0, malloc(length * size)};
  return q;
}
void vQueueDelete(QueueHandle_t q) {
  free(q->items);
  free(q);
}
unsigned uxQueueSpacesAvailable(QueueHandle_t q) {
  return q->length - q->count;
}
BaseType_t xQueueSend(QueueHandle_t q, const void *item, uint32_t ticks) {
  if (q->count == q->length)
    return 0;
  memcpy(q->items + q->size * q->count++, item, q->size);
  return pdTRUE;
}
BaseType_t xQueueReceive(QueueHandle_t q, void *item, uint32_t ticks) {
  if (!q->count)
    return 0;
  memcpy(item, q->items, q->size);
  memmove(q->items, q->items + q->size, q->size * --q->count);
  return pdTRUE;
}
struct Mutex {
  bool taken;
};
SemaphoreHandle_t xSemaphoreCreateMutex(void) {
  return calloc(1, sizeof(struct Mutex));
}
BaseType_t xSemaphoreTake(SemaphoreHandle_t m, uint32_t ticks) {
  if (m->taken)
    abort();
  m->taken = true;
  return pdTRUE;
}
BaseType_t xSemaphoreGive(SemaphoreHandle_t m) {
  m->taken = false;
  return pdTRUE;
}

// ---- Radio
static struct {
  uint8_t mac[6], channel;
} peers[20];
static int peer_count;
static uint8_t radio_channel;
static uint16_t refused_channels;
static esp_err_t send_result;
static int slow_send_ms;
static esp_now_recv_cb_t recv_cb;
static esp_now_send_cb_t send_cb;
static comms_recv_cb_t ble_recv_cb;
static comms_send_cb_t ble_send_cb;
static bool ble_up;
static void board_hears(const uint8_t *mac, const uint8_t *data, size_t len);

esp_err_t nvs_flash_init(void) { return ESP_OK; }
esp_err_t nvs_flash_erase(void) { return ESP_OK; }
esp_err_t esp_event_loop_create_default(void) { return ESP_OK; }
esp_err_t esp_event_loop_delete_default(void) { return ESP_OK; }
esp_err_t esp_wifi_get_mode(wifi_mode_t *mode) { return ESP_ERR_WIFI_NOT_INIT; }
esp_err_t esp_wifi_init(const wifi_init_config_t *config) { return ESP_OK; }
esp_err_t esp_wifi_deinit(void) { return ESP_OK; }
esp_err_t esp_wifi_set_mode(wifi_mode_t mode) { return ESP_OK; }
esp_err_t esp_wifi_start(void) { return ESP_OK; }
esp_err_t esp_wifi_stop(void) { return ESP_OK; }
esp_err_t esp_wifi_set_ps(int ps) { return ESP_OK; }
esp_err_t esp_wifi_set_max_tx_power(int8_t power) { return ESP_OK; }
esp_err_t esp_wifi_set_country(const wifi_country_t *country) { return ESP_OK; }
esp_err_t esp_wifi_set_channel(uint8_t channel, int second) {
  bool ok = !(refused_channels >> channel & 1);
  radio_line("c %d %d", channel, ok);
  if (ok)
    radio_channel = channel;
  return ok ? ESP_OK : ESP_ERR_INVALID_ARG;
}
esp_err_t esp_now_init(void) { return ESP_OK; }
esp_err_t esp_now_deinit(void) { return ESP_OK; }
esp_err_t esp_now_register_recv_cb(esp_now_recv_cb_t cb) { recv_cb = cb; return ESP_OK; }
esp_err_t esp_now_register_send_cb(esp_now_send_cb_t cb) { send_cb = cb; return ESP_OK; }
esp_err_t esp_now_unregister_recv_cb(void) { recv_cb = NULL; return ESP_OK; }
esp_err_t esp_now_unregister_send_cb(void) { send_cb = NULL; return ESP_OK; }
static int find_peer(const uint8_t *mac) {
  for (int i = 0; i < peer_count; ++i)
    if (!memcmp(peers[i].mac, mac, 6))
      return i;
  return -1;
}
static const char *hex6(const uint8_t *mac) {
  static char text[13];
  for (int i = 0; i < 6; ++i)
    sprintf(text + 2 * i, "%02x", mac[i]);
  return text;
}
bool esp_now_is_peer_exist(const uint8_t *mac) { return find_peer(mac) >= 0; }
esp_err_t esp_now_add_peer(const esp_now_peer_info_t *peer) {
  if (peer->encrypt || find_peer(peer->peer_addr) >= 0)
    abort();
  memcpy(peers[peer_count].mac, peer->peer_addr, 6);
  peers[peer_count++].channel = peer->channel;
  radio_line("a %s %d", hex6(peer->peer_addr), peer->channel);
  return ESP_OK;
}
esp_err_t esp_now_del_peer(const uint8_t *mac) {
  int i = find_peer(mac);
  if (i < 0)
    return ESP_ERR_ESPNOW_NOT_FOUND;
  peers[i] = peers[--peer_count];
  radio_line("d %s", hex6(mac));
  return ESP_OK;
}
esp_err_t esp_now_get_peer(const uint8_t *mac, esp_now_peer_info_t *peer) {
  int i = find_peer(mac);
  if (i < 0)
    return ESP_ERR_ESPNOW_NOT_FOUND;
  peer->channel = peers[i].channel;
  return ESP_OK;
}
static esp_err_t on_air(const uint8_t *mac, const uint8_t *data, size_t len, bool known) {
  char text[600];
  esp_err_t result = !known ? ESP_ERR_ESPNOW_NOT_FOUND : send_result;
  int n = sprintf(text, "s %s ", hex6(mac));
  for (size_t i = 0; i < len; ++i)
    n += sprintf(text + n, "%02x", data[i]);
  radio_line("%s %x", text, result);
  if (!result)
    board_hears(mac, data, len);
  now += slow_send_ms;
  return result;
}
esp_err_t esp_now_send(const uint8_t *mac, const uint8_t *data, size_t len) {
  return on_air(mac, data, len, find_peer(mac) >= 0);
}
// The BLE driver is only a recorder here: its own port has its own tests.
static esp_err_t ble_init(void) { ble_up = true; return ESP_OK; }
static esp_err_t ble_deinit(void) { ble_up = false; return ESP_OK; }
static bool ble_is_initialized(void) { return ble_up; }
static esp_err_t ble_recv(comms_recv_cb_t cb) { ble_recv_cb = cb; return ESP_OK; }
static esp_err_t ble_sent(comms_send_cb_t cb) { ble_send_cb = cb; return ESP_OK; }
static esp_err_t ble_discovery(comms_discovery_cb_t cb) { return ESP_OK; }
static esp_err_t ble_send(const uint8_t *mac, const uint8_t *data, size_t len) {
  uint8_t wrapped[300];
  len = comms_write_headers(wrapped, sizeof(wrapped), data, len, COMMS_TYPE_BLE);
  return on_air(mac, wrapped, len, true);
}
static esp_err_t ble_connect(const uint8_t *mac, uint8_t channel) {
  radio_line("a %s %d", hex6(mac), channel);
  return ESP_OK;
}
static esp_err_t ble_disconnect(const uint8_t *mac) {
  radio_line("d %s", hex6(mac));
  return ESP_OK;
}
static bool ble_exists(const uint8_t *mac) { return true; }
static uint8_t ble_channel(const uint8_t *mac) { return 0; }
static esp_err_t ble_set_channel(uint8_t channel) { return ESP_OK; }
const CommsDriver ble_driver = {COMMS_TYPE_BLE, "BLE", ble_init, ble_deinit, ble_is_initialized, ble_recv, ble_sent,
                                ble_discovery, ble_send, ble_connect, ble_disconnect, ble_exists, ble_channel,
                                ble_set_channel};

// ---- The rest of the application
RemoteData remote_data;
static bool forwards = true, pairing_screen;
bool input_router_forwards_to_board(void) { return forwards; }
bool is_pairing_screen_active(void) { return pairing_screen; }
void reset_sleep_timer(void) {}
void pairing_ui_secret_received(uint32_t secret) { add(&log_text, "l %lld ui secret %08x\n", now, secret); }
void pairing_ui_completed(void) { add(&log_text, "l %lld ui completed\n", now); }
void pairing_ui_incompatible_receiver(uint8_t version, uint8_t minimum) {
  add(&log_text, "l %lld ui incompatible %d %d\n", now, version, minimum);
}
// From settings.c.
int8_t get_default_device_index(void) { return settings_get_pairing().default_index; }
bool get_paired_device(uint8_t index, PairedDevice *out) {
  PairingSettings pairing = settings_get_pairing();
  if (index >= pairing.device_count)
    return false;
  *out = pairing.devices[index];
  return true;
}
void set_default_device_index(int8_t index) {
  if (settings_select_device(index)) {
    PairedDevice device;
    if (get_paired_device(index, &device))
      stats_set_vehicle_type(device.vehicle_type);
    stats_update();
  }
}
esp_err_t save_pairing_data(void) {
  sim_log('I', "PUBREMOTE-SETTINGS", "Saving pairing data...");
  settings_remember_active_peer();
  PairingSettings pairing = settings_get_pairing();
  if (pairing.default_index >= 0) {
    stats_set_vehicle_type(pairing.devices[pairing.default_index].vehicle_type);
    stats_update();
  }
  return ESP_OK;
}

// ---- Board
static struct {
  uint8_t mac[6], channel;
  uint32_t secret;
  bool on, version_asked, bond_seen;
  int64_t heard, next_packet;
  int period;
} board;
static void board_hears(const uint8_t *mac, const uint8_t *data, size_t len) {
  bool ble = comms_get_active_type() == COMMS_TYPE_BLE;
  if (!board.on || memcmp(mac, board.mac, 6) || (!ble && radio_channel != board.channel))
    return;
  board.heard = now;
  uint8_t command = data[ble ? 2 : 1];
  if (command == 5)
    board.version_asked = true;
  if (command == 11)
    board.bond_seen = true;
}
static void receive(const uint8_t *mac, uint8_t channel, int rssi, const uint8_t *data, size_t len) {
  add(&event_text, "e %lld R %s %d %d ", now, hex6(mac), channel, rssi);
  add_hex(&event_text, data, len);
  add(&event_text, "\n");
  uint8_t copy[300], source[6];
  memcpy(copy, data, len);
  memcpy(source, mac, 6);
  if (comms_get_active_type() == COMMS_TYPE_BLE) {
    if (ble_recv_cb)
      ble_recv_cb(source, copy, (int)len, channel, rssi);
  }
  else if (recv_cb) {
    sim_rx_ctrl_t rx = {channel, rssi};
    esp_now_recv_info_t info = {source, NULL, &rx};
    recv_cb(&info, copy, (int)len);
  }
}
static size_t header(uint8_t *out) {
  size_t n = 0;
  if (comms_get_active_type() == COMMS_TYPE_BLE)
    out[n++] = 36;
  out[n++] = 169;
  return n;
}
static void board_sends(const uint8_t *data, size_t len) {
  uint8_t packet[300];
  size_t n = header(packet);
  memcpy(packet + n, data, len);
  receive(board.mac, comms_get_active_type() == COMMS_TYPE_BLE ? 0 : board.channel, -40 - (int)below(55), packet,
          n + len);
}
static void telemetry(void) {
  uint8_t data[40];
  data[0] = 100;
  for (int i = 1; i < 40; ++i)
    data[i] = (uint8_t)rnd();
  data[1] = board.secret >> 24, data[2] = board.secret >> 16, data[3] = board.secret >> 8, data[4] = board.secret;
  data[23] = data[24] = data[25] = data[26] = 0;
  size_t len = 34;
  if (chance(4))
    data[1 + below(4)] ^= 1; // wrong secret
  if (chance(4))
    len = below(41); // wrong length
  if (chance(2))
    data[0] = chance(50) ? 135 : (uint8_t)rnd(); // other command
  board_sends(data, len);
}
static void noise(void) {
  uint8_t data[30], mac[6];
  size_t len = 1 + below(29);
  for (int i = 0; i < 30; ++i)
    data[i] = (uint8_t)rnd();
  for (int i = 0; i < 6; ++i)
    mac[i] = (uint8_t)rnd();
  if (chance(50))
    data[0] = 169;
  receive(mac, 1 + below(14), -90, data, len);
}

// ---- Scenarios
static bool paired_start, jitter, stick_moves;
static int pairing_step;
static void simple_event(const char *format, ...) {
  char line[200];
  va_list args;
  va_start(args, format);
  vsnprintf(line, sizeof(line), format, args);
  va_end(args);
  add(&event_text, "e %lld %s\n", now, line);
}
static float stick(void) {
  switch (below(6)) {
  case 0:
    return 0.0f;
  case 1:
    return -0.0f;
  case 2:
    return 1.0f;
  default:
    return (float)((int)below(2001) - 1000) / 1000.0f;
  }
}
static void set_input(void) {
  // Field by field, as remoteinputs.c does: the transmitter compares the whole
  // struct, and in the firmware its padding byte is always 0.
  remote_data.js_y = stick();
  remote_data.js_x = stick();
  remote_data.bt_c = chance(20);
  remote_data.bt_z = chance(10);
  remote_data.is_rev = chance(5);
  uint32_t y, x;
  memcpy(&y, &remote_data.js_y, 4);
  memcpy(&x, &remote_data.js_x, 4);
  simple_event("I %08x %08x %d %d %d", y, x, remote_data.bt_c, remote_data.bt_z, remote_data.is_rev);
}
static void user_connects(void) {
  simple_event("C");
  connection_set_auto_reconnect(true);
  connection_connect_to_default_peer();
}
static void user_disconnects(void) {
  simple_event("D");
  connection_set_auto_reconnect(false);
  connection_update_state(CONNECTION_STATE_DISCONNECTED);
  comms_disconnect_peer(settings_get_pairing().remote_addr);
}
static void open_pairing(void) {
  simple_event("P 1");
  pairing_screen = true;
  comms_disconnect_peer(settings_get_pairing().remote_addr);
  connection_update_state(CONNECTION_STATE_DISCONNECTED);
  connection_update_pairing_state(PAIRING_STATE_UNPAIRED);
}
static void close_pairing(void) {
  simple_event("P 0");
  pairing_screen = false;
  connection_refresh_pairing_state();
}
static void pairing_board(void) {
  uint8_t data[10] = {10};
  bool ble = comms_get_active_type() == COMMS_TYPE_BLE;
  if (!pairing_screen || (!ble && radio_channel != board.channel))
    return;
  switch (connection_get_pairing_state()) {
  case PAIRING_STATE_UNPAIRED:
    memcpy(data + 1, board.mac, 6);
    if (chance(10))
      data[1 + below(6)] ^= 1;
    data[7] = chance(20) ? 0 : board.channel;
    board_sends(data, chance(10) ? 7 : 8);
    break;
  case PAIRING_STATE_PAIRING:
    if (board.bond_seen) {
      data[0] = 11;
      data[1] = board.secret >> 24, data[2] = board.secret >> 16, data[3] = board.secret >> 8, data[4] = board.secret;
      board_sends(data, chance(15) ? 4 : 5);
    }
    break;
  case PAIRING_STATE_PENDING:
    data[0] = 12;
    data[1] = !chance(25);
    board_sends(data, chance(15) ? 3 : 2);
    break;
  default:
    break;
  }
}
static void event_slot(int kind) {
  if (board.version_asked && kind != 5) {
    board.version_asked = false;
    uint8_t version[8] = {5, 0, 0, 0, 0, (uint8_t)(chance(12) ? below(2) : 2 + below(4)), 0, (uint8_t)below(5)};
    if (chance(70))
      board_sends(version, chance(75) ? 8 : 4 + below(4));
  }
  if (now >= board.next_packet) {
    board.next_packet = now + board.period;
    if (kind == 2)
      pairing_board();
    if (board.on && board.heard >= 0 && now - board.heard < 1000)
      telemetry();
  }
  if (jitter ? now % 10 == 3 : (stick_moves && chance(1)))
    set_input();
  if (kind == 5) {
    // Nobody touches the remote, so both timeouts run out: at first the board is
    // silent. The user connects once more, the board answers for 10 s and is lost. It
    // never tells its version, so all requests for it go out.
    // Packets that come after the end must change nothing.
    board.on = now >= 40000 && now < 50000;
    if (now == 40003)
      user_connects();
    if (now >= 85000 && now % 100 == 3)
      telemetry();
    return;
  }
  if (now % 100 != 3)
    return;
  // Slow changes.
  if (chance(jitter ? 10 : 1))
    jitter = !jitter;
  if (chance(1)) {
    forwards = !forwards;
    simple_event("W %d", forwards);
  }
  if (chance(2))
    noise();
  if (chance(1))
    for (int i = 0, n = 8 + below(8); i < n; ++i)
      telemetry(); // more than the queue holds
  if (kind != 3 && chance(2)) {
    board.on = !board.on;
    if (board.on && chance(50))
      board.channel = 1 + below(refused_channels ? 11 : 14);
  }
  if (chance(send_result ? 30 : 1)) {
    send_result = send_result ? ESP_OK : ESP_ERR_NO_MEM;
    simple_event("E %x", send_result);
  }
  if (chance(3)) {
    bool ok = chance(30);
    simple_event("K %d", ok);
    esp_now_send_info_t info = {board.mac};
    if (comms_get_active_type() == COMMS_TYPE_BLE) {
      if (ble_send_cb)
        ble_send_cb(board.mac, ok);
    }
    else if (send_cb)
      send_cb(&info, ok ? ESP_NOW_SEND_SUCCESS : ESP_NOW_SEND_FAIL);
  }
  if (kind == 4) {
    // The receiver and the connection task do not run here.
    if (chance(8)) {
      slow_send_ms = slow_send_ms ? 0 : 1 + below(30);
      simple_event("T %d", slow_send_ms);
    }
    if (chance(5)) {
      ConnectionState state = chance(60) ? CONNECTION_STATE_CONNECTED : below(4);
      simple_event("G %d", state);
      connection_update_state(state);
    }
    if (chance(40)) {
      simple_event("B");
      BoardTelemetry reading = {0};
      stats_publish_board(&reading, now);
    }
  }
  if (kind == 2) {
    if (chance(2)) {
      if (pairing_screen)
        close_pairing();
      else
        open_pairing();
    }
    if (!pairing_screen)
      board.bond_seen = false;
  }
  else if (chance(1))
    user_disconnects();
  else if (connection_get_state() == CONNECTION_STATE_DISCONNECTED && chance(10))
    user_connects();
}

// kind 0: mixed, 1: some channels refused, 2: pairing, 3: board never answers, 4: transmitter only, slow sends, 5: left alone until the
// timeouts
static void scenario(int number, int kind, bool ble, int seconds) {
  seed = 0x9E3779B9u * (uint32_t)(number + 1);
  board.on = kind != 3;
  board.period = 60 + 20 * (int)below(12);
  board.heard = -1;
  board.secret = rnd();
  board.channel = (uint8_t)(1 + below(kind == 1 ? 11 : 14));
  for (int i = 0; i < 6; ++i)
    board.mac[i] = (uint8_t)rnd();
  refused_channels = kind == 1 ? 7 << 12 : 0;
  stick_moves = number % 3 != 0;

  SettingsSnapshot initial = {0};
  PairingSettings *p = &initial.pairing;
  p->default_index = -1;
  memset(p->remote_addr, 0xff, 6);
  p->channel = 1;
  p->secret_code = UINT32_MAX;
  paired_start = kind != 2 || chance(50);
  if (paired_start) {
    memcpy(p->remote_addr, board.mac, 6);
    p->channel = ble ? 0x80 | below(2) : chance(50) ? board.channel : 1 + below(11);
    p->secret_code = board.secret;
    if (number % 5 != 4) { // else data of an old version, without a list
      p->device_count = 1;
      p->default_index = 0;
      memcpy(p->devices[0].mac, board.mac, 6);
      p->devices[0].channel = p->channel;
      p->devices[0].secret_code = p->secret_code;
      p->devices[0].vehicle_type = (uint8_t)below(3);
    }
  }
  printf("S %d %s %d %d %d %s %d %08x %d\n", number, ble ? "ble" : "espnow", kind, seconds, refused_channels,
         hex6(p->remote_addr), p->channel, p->secret_code, p->device_count ? p->devices[0].vehicle_type : -1);
  settings_state_init(&initial);
  add(&log_text, "");
  add(&event_text, "");
  if (ble)
    comms_select_driver(COMMS_TYPE_BLE);
  sim_check(comms_init());

  for (now = 0; now < seconds * 1000; ++now) {
    if (now == 0 && kind != 4)
      sim_check(receiver_start());
    if (now == 1)
      sim_check(transmitter_start());
    if (now == 2) {
      if (kind != 4)
        connection_init();
      else {
        connection_refresh_pairing_state();
        connection_connect_to_default_peer();
      }
    }
    run_tasks();
    if (now % 5 == 3)
      event_slot(kind);
  }
  end_run();
  fwrite(event_text.text, 1, event_text.used, stdout);
  fwrite(radio_text.text, 1, radio_text.used, stdout);
  fwrite(log_text.text, 1, log_text.used, stdout);
  RemoteStats s = stats_snapshot();
  PairingSettings e = settings_get_pairing();
  uint32_t speed;
  memcpy(&speed, &s.speed, 4);
  printf("f %d %d %d %lld %08x %d %d %d %d %s %d %08x %d %d", connection_get_state(), connection_get_pairing_state(),
         connection_get_auto_reconnect(), s.lastUpdated, speed, s.dutyCycle, s.batteryPercentage, s.signalStrength,
         s.vehicleType, hex6(e.remote_addr), e.channel, e.secret_code, e.device_count, e.default_index);
  // Watchdog resets, that is passes of each loop.
  for (int i = 0; i < task_count; ++i)
    printf(" %d", tasks[i].resets);
  printf("\n");
}

int main(int argc, char **argv) {
  // One scenario per process, because the C files keep their state in statics.
  main_fiber = ConvertThreadToFiber(NULL);
  int number = atoi(argv[1]);
  static const struct {
    int kind;
    bool ble;
    int seconds;
  } list[] = {
      {0, false, 40}, {0, false, 40}, {0, true, 40}, {1, false, 40}, {2, false, 40}, {2, true, 30}, {3, false, 70},
      {3, true, 65},  {4, false, 20}, {4, true, 20}, {0, false, 60}, {0, true, 60},  {1, false, 60}, {2, false, 60},
      {0, false, 45}, {0, true, 45},  {4, false, 30}, {4, true, 30}, {2, true, 45},  {1, false, 90}, {0, false, 90},
      {0, true, 90},  {2, false, 90}, {0, false, 50}, {5, false, 90}, {5, true, 90},
  };
  if (number >= (int)(sizeof(list) / sizeof(*list)))
    return 3;
  scenario(number, list[number].kind, list[number].ble, list[number].seconds);
  fflush(stdout);
  return 0;
}
