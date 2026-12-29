# Numbers and test results of the C++ firmware

What the Rust firmware is compared with. Board: `pingumote_esp32s3_touch_amoled_132`.

## Which build

- An existing build of commit `82ecb0bf` (0.11.6) with ESP-IDF 6.1.0 and `TEST_MODE=0`. It was only
  copied from another working tree, not made for the port. The tree had no local edits.
- The port is level with master `3bb5dd87` (0.12.1) with ESP-IDF 6.1.1 and Slint 1.20.1. The build lacks these changes:
  the charger start-up retry in `charge_driver.c`, the `settings_ver` key in `settings.c`, the reset of a scrolling
  menu in `menu.slint` and `app-window.slint`, Slint 1.20.1 in place of 1.19.6, and three fixes: neutral after failed stick
  readings (#430), no saved text in the log (#431), and "Delete" on the boards page (#432). All other files in `firmware/` are the same.
- The commit that brought Slint 1.20 names 46 KB more flash, 7 to 18 % faster full redraws on Pingumote, and page slides
  with 53 to 56 FPS. The tables below do not have that.
- `docs/render-performance.md` compares both ESP-IDF versions with the same source. Version 6.1.1 adds 22,976
  bytes to the application image, 1,384 bytes of IRAM code and 296 bytes of `.data` and `.bss`, and the heap starts 1,568 bytes
  later. Add this to the numbers below to compare with today's firmware. No clean build of 0.11.7 was
  at hand: the only one found has a temporary benchmark in it.

Repeat the report with `python firmware/tools/size_report.py firmware.elf --map PubRemote.map`. For the Rust
firmware: `python firmware/tools/size_report.py pubmote --compare firmware.elf`.

## Memory at link time

| Memory | Bytes |
| --- | ---: |
| `firmware.bin` | 4,377,056 |
| Flash, code (`.flash.text`) | 3,211,136 |
| Flash, constants (`.flash.rodata`, app description, TLS image) | 990,492 |
| IRAM, code and vectors | 147,712 |
| DRAM `.data` | 27,244 |
| DRAM `.bss` | 37,440 |
| Static internal RAM, sum of the three rows above | 212,396 |
| PSRAM `.bss` | 0 |
| RTC fast memory, code and data | 552 |
| RTC slow memory | 72 |

- The app slot holds 0x6F0000 (7,274,496) bytes, so the image uses 60 % of it.
- The heap starts at `0x3fcbbdb0`.
- I-cache and D-cache take 32 KB each.
- Code runs from PSRAM on every board but avaspark (`CONFIG_SPIRAM_FETCH_INSTRUCTIONS=y`): the start-up
  code copies `.flash.text` there. That takes PSRAM the table does not show. Constants stay in flash.

### By library

| Part | IRAM | `.data` | `.bss` | Internal RAM | Flash |
| --- | ---: | ---: | ---: | ---: | ---: |
| Rest of ESP-IDF, libc, C++ runtime, components, padding | 83,444 | 13,804 | 6,417 | 103,665 | 446,913 |
| Wi-Fi, PHY and coexistence | 25,312 | 7,761 | 11,218 | 44,291 | 317,400 |
| Bluetooth controller and NimBLE | 21,258 | 701 | 890 | 22,849 | 169,870 |
| FreeRTOS | 17,504 | 4,236 | 1,068 | 22,808 | 2,547 |
| Our own files, with the C++ code Slint generates | 64 | 322 | 11,337 | 11,723 | 2,119,123 |
| lwIP, TLS, HTTP | 80 | 168 | 5,248 | 5,496 | 386,573 |
| Slint library | 50 | 252 | 1,262 | 1,564 | 759,202 |

The largest single users of internal RAM: `libfreertos` 22,808, `libbtdm_app` 21,309,
`libesp_hw_support` 21,059, `libpp` 19,294, `libspi_flash` 13,772, `libnet80211` 12,787,
`libesp_driver_rmt` 9,311, `libphy` 8,470, `libheap` 6,708, `charge_time.c` 5,245.

The first row includes 3,035 bytes of padding. The linker merges equal strings and counts them for the
first file that has them, so the flash number of a single file can be far too high. The sums are right.

## Task stacks

Internal RAM unless marked. Core and priority as set in the source; "any" means not pinned.

| Task | Stack (bytes) | Priority | Core | Where |
| --- | ---: | ---: | --- | --- |
| `slint_event_loop` | 32,768 | 20 | 1 | `display/slint_display.cpp` |
| `slint_input_task` | 2,048 | 20 | 0 | `display/slint_display.cpp` |
| `panel_init` (start-up only) | 4,096 | 1 | any | `display/slint_display.cpp` |
| `connection_task` | 3,072 | 20 | 0 | `remote/connection.c` |
| `receiver_task` | 4,096 | 20 | 0 | `remote/receiver.c` |
| `transmitter_task` | 4,096 | 20 | 0 | `remote/transmitter.c` |
| `thumbstick_task` | 3,072 | 20 | 0 | `remote/remoteinputs.c` |
| `power_management_task` | 3,072 | 2 | any | `remote/powermanagement.c` |
| `radio-session` (on demand) | 4,096 | 4 | any | `remote/radio_session.c` |
| `imu_init` (start-up only) | 4,096 | 1 | any | `main.c` |
| `imu_calibration_task` (on its page) | 3,072 | 2 | any | `screens/imu_calibration_screen.cpp` |
| `calibration_task` (on its page) | 4,096 | 2 | any | `screens/input_calibration_screen.cpp` |
| `update-task` (during an update) | 8,192 | 5 | any | `screens/update_screen.cpp` |
| `wifi-page` (during a Wi-Fi action) | 6,144 | 4 | any | `screens/wifi_screen.cpp` |
| `test_mode_task` (`TEST_MODE=1`) | 4,096 | 5 | any | `remote/test_mode.c` |
| `imu_task`, PSRAM | 4,096 | 2 | any | `remote/imu.c` |
| `monitor_task`, PSRAM | 4,096 | 5 | any | `remote/vehicle_state.c` |
| `orchestrator`, PSRAM | 4,096 | 1 | any | `remote/orchestrator.c` |
| `led_task`, PSRAM | 2,048 | 2 | any | `remote/led.c` |
| `buzzer_task`, PSRAM | 1,024 | 2 | any | `remote/buzzer.c` |
| `ble_rssi_poll`, PSRAM | 3,072 | 2 | any | `modules/transport/src/comms_ble.c` |

`create_psram_task` falls back to a normal task when PSRAM has no room for the stack.

System tasks from `sdkconfig`: main 8,192; `esp_timer` 3,584; event loop 2,304; TCP/IP 3,072 (priority
18); NimBLE host 4,096 (core 0); FreeRTOS timer service 2,048 (priority 1); idle 1,536 per core; IPC 1,280
per core; interrupt stack 2,096 per core; core dump 1,792.

## Heap and speed on a device

Nobody measured these for the port. They come from `docs/render-performance.md`, which names the exact
builds. The numbers are from different versions, so compare them with care.

| What | Value |
| --- | --- |
| Free internal heap, menu | 24,963 to 33,039 bytes |
| Free internal heap, statistics | 57,223 to 65,227 bytes |
| Lowest free internal heap since boot | about 1,024 to 1,056 bytes |
| Free PSRAM, menu | about 5.3 MB, largest block 5,242,880 bytes |
| Animated test scene, code in flash | 34.4 and 36.3 FPS |
| Animated test scene, code in PSRAM | 54.6 and 57.3 FPS |
| Menu scrolling | 48.3 FPS |
| Slide from Menu to Settings and back, page cache on, ESP-IDF 6.1.1 | 51.5 and 48.2 FPS |
| The same, page cache off | 22.2 and 21.5 FPS |
| Lowest free internal heap during these slides | 9.7 KB, largest block 8.7 KB |
| UI stack, highest use | 34,988 bytes with Slint fork 1.19.4, 16,844 bytes with 1.19.6 |

The Slint page cache needs 868,624 bytes of PSRAM at 466x466 and 230,400 bytes at 240x240
(`docs/slint-renderer.md`).

## Existing tests

Run on an exported copy, so nothing in the repository changed. Windows: MSVC 19.38 and Python. Linux:
Ubuntu 24.04 in WSL, gcc 13.3 and Python 3.12. The code is `330bb41e` (0.11.7), except where a row says so.

| Test | Where | Result |
| --- | --- | --- |
| `tests/CMakeLists.txt` | Windows | 25 of 25 CTest targets pass |
| `tests/radio` through `test_radio.py` | Windows | passes, 9 CMake targets (run at `f7a3cca6`) |
| `tests/dma` | Windows | **does not compile**: the test is older than the page cache code |
| `test_cmake_inputs.py` | Windows | 11 pass |
| `test_firmware_boundaries.py` | Windows | 15 pass |
| `test_games.py` | Windows | 12 pass |
| `test_input_router.py` | Windows, Linux | 1 passes |
| `test_pages_publish.py` | Windows | 4 pass |
| `test_simulator_visuals.py` | Windows | 2 pass |
| `test_slint_codegen.py` | Windows | 9 pass; at `0be61923` 12 pass |
| `test_slint_fonts.py` | Windows, Linux | 1 passes, 1 skipped: it needs `SLINT_COMPILER` |
| `test_slint_headers.py` | Linux | 4 pass (run at `f7a3cca6`) |
| `test_charge_diagnostics.py` | Linux | 4 pass |
| `test_charge_estimator.py` | Linux | 3 pass |
| `test_charge_led.py` | Linux | 1 passes |
| `test_extras_screen.py` | Linux | 1 passes |
| `test_shipping_mode.py` | Linux | 1 passes |
| `test_stats_dimming.py` | Linux | **2 of 2 fail to compile**: the stub in the test lacks `INPUT_ACTION_STICK_LEFT` and `INPUT_ACTION_STICK_RIGHT` |
| `tests/ui_gestures.rs` with `ui_cache.rs` | Windows, Rust 1.98.1, Slint fork `mcu-v1.19.6` | 20 pass; at `0be61923` with `mcu-v1.20.1` 21 pass |
| `scripts/simulator.py test` | Windows, 466x466 | passes, 65 callbacks |
| `simulator_publish_test.cjs` | Windows, Node | 4 pass |
| `simulator_browser_test.py` | - | not run: it needs Playwright and a browser |
| `api/tests`, `firmware_tool/tests` | - | not run: not firmware, and nothing there changes |

No CI job runs `tests/dma`, `test_stats_dimming.py` or `tests/ui_gestures.rs`, so nobody saw the first two break.
The checks of those two old tests still count: the Rust port has to cover them.
