// "Delete Board" and "Pair New Board" share one dialog. Each must act on its own question.
#include <cassert>
#include <cstdint>
#include <cstdio>
#include <deque>
#include <functional>
#include <memory>
#include <string>
#include <vector>

#define ESP_LOGI(tag, ...) ((void)(tag))
typedef int esp_err_t;
constexpr esp_err_t ESP_OK = 0, ESP_FAIL = -1, ESP_ERR_INVALID_ARG = 0x102;
enum CommsType {
  COMMS_TYPE_ESPNOW,
  COMMS_TYPE_BLE
};
enum class Screen {
  Boards,
  Menu,
  Pairing
};
struct PairedDevice {
  uint8_t mac[6];
};

static std::vector<int> deleted;
static std::vector<CommsType> switched;
static esp_err_t switch_result = ESP_OK;

int get_paired_device_count() {
  return 2;
}
int get_default_device_index() {
  return 0;
}
bool get_paired_device(int index, PairedDevice *device) {
  *device = {{1, 2, 3, 4, 5, static_cast<uint8_t>(index)}};
  return true;
}
CommsType settings_get_board_comms_mode(int) {
  return COMMS_TYPE_ESPNOW;
}
CommsType settings_get_active_comms_mode() {
  return COMMS_TYPE_ESPNOW;
}
bool set_active_paired_device(int) {
  return true;
}
bool delete_paired_device_index(uint8_t index) {
  deleted.push_back(index);
  return true;
}
esp_err_t connection_switch_comms_mode(CommsType mode) {
  switched.push_back(mode);
  return switch_result;
}
void connection_connect_to_default_peer() {
}

namespace slint
{
using SharedString = std::string;
template <class T> struct VectorModel {
  std::vector<T> rows;
  void push_back(const T &row) {
    rows.push_back(row);
  }
};
static std::deque<std::function<void()>> events;
void invoke_from_event_loop(std::function<void()> event) {
  events.push_back(std::move(event));
}
} // namespace slint

static void run_events() {
  while (!slint::events.empty()) {
    auto event = std::move(slint::events.front());
    slint::events.pop_front();
    event();
  }
}

struct PairedBoard {
  slint::SharedString mac;
  int index;
  bool is_active, is_ble;
};

struct UiState {
  mutable Screen screen = Screen::Boards;
  mutable bool dialog = false;
  mutable std::string title, message;
  mutable std::function<void()> accepted = [] {}, rejected = [] {};
  void set_screen(Screen value) const {
    screen = value;
  }
  void set_show_confirm_dialog(bool value) const {
    dialog = value;
  }
  void set_confirm_dialog_title(const char *value) const {
    title = value;
  }
  void set_confirm_dialog_message(const char *value) const {
    message = value;
  }
  void set_confirm_dialog_confirm_text(const char *) const {
  }
  void set_confirm_dialog_cancel_text(const char *) const {
  }
  void set_confirm_dialog_variant(const char *) const {
  }
  void set_confirm_dialog_cancel_variant(const char *) const {
  }
  void set_paired_boards(std::shared_ptr<slint::VectorModel<PairedBoard>>) const {
  }
  void on_confirm_dialog_accepted(std::function<void()> callback) const {
    accepted = std::move(callback);
  }
  void on_confirm_dialog_rejected(std::function<void()> callback) const {
    rejected = std::move(callback);
  }
};
static struct Window {
  UiState state;
  template <class T> const T &global() {
    return state;
  }
} window;
Window *get_slint_window() {
  return &window;
}

bool ui_operation_start(const char *, std::function<esp_err_t()> work, std::function<void()> completed) {
  if (work() == ESP_OK)
    completed();
  return true;
}

static const char *TAG = "test";
#include "boards_screen.inc"

static void press(const std::function<void()> &button) {
  auto callback = button; // It may be replaced while it runs
  callback();
  run_events();
}

int main() {
  const UiState &ui = window.state;
  setup_boards_properties();
  run_events();

  handle_delete_board(1);
  run_events();
  assert(ui.dialog && ui.title == "Delete Board");
  press(ui.rejected);
  assert(!ui.dialog && deleted.empty());

  // A failed radio switch leaves the user on this page
  switch_result = ESP_FAIL;
  for (bool ble : {false, true}) {
    handle_boards_pair_new();
    run_events();
    assert(ui.dialog && ui.title == "Pair New Board");
    switched.clear();
    press(ble ? ui.rejected : ui.accepted);
    assert(!ui.dialog && ui.screen == Screen::Boards);
    assert((switched == std::vector<CommsType>{ble ? COMMS_TYPE_BLE : COMMS_TYPE_ESPNOW}));

    // "Cancel" must not start pairing
    switched.clear();
    handle_delete_board(1);
    run_events();
    press(ui.rejected);
    assert(!ui.dialog && deleted.empty() && switched.empty());
  }

  // "Delete" must delete, and not start pairing
  switch_result = ESP_OK;
  handle_delete_board(1);
  run_events();
  press(ui.accepted);
  assert(!ui.dialog && deleted == std::vector<int>{1} && ui.screen == Screen::Boards);

  // Two quick taps: the board named last is the one that goes
  deleted.clear();
  handle_delete_board(0);
  handle_delete_board(1);
  run_events();
  assert(ui.message.find("05:01") != std::string::npos);
  press(ui.accepted);
  assert(deleted == std::vector<int>{1});

  // Deleting does not break pairing
  handle_boards_pair_new();
  run_events();
  press(ui.accepted);
  assert(ui.screen == Screen::Pairing);

  std::puts("boards screen tests passed");
}
