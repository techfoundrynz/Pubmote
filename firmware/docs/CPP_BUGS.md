# Bugs found in the C++ firmware

Found while the C++ code was read and compared for the port, at firmware 0.11.7. The C++ code of
`3bb5dd87` (0.12.1) still has them, but for those under "Fixed in C++ since then". Paths are relative to `firmware/`. Almost all come from reading the source. "Seen" says where one was made to happen.

"Kept" means that the Rust firmware does the same. That is the rule of the port, above all for everything between the stick
and the board. "Avoided" means that the Rust firmware does not have the bug.

## Fixed in the port, as decided

The user approved these four fixes on 2026-12-29. The first column is about the C++ code of `3bb5dd87`.

| Bug in C++ | Where | Effect | Now in Rust |
| --- | --- | --- | --- |
| **Empty battery without the SY6970 charger chip** | `src/remote/powermanagement.c:571`, `src/charge/charge_driver.c:159` | Below 3.0 V the remote plays the error sound again and again, but does not turn off. The function that should do it is empty for these boards | Still the sound at once. After 5 s with only low readings, at least five, it turns off as with the power button: it saves first and the button wakes it. One good reading or USB power starts the time again. A failed reading does not count. [Details](areas/power.md#an-empty-battery) |
| **A stick value can become "not a number"** | `src/remote/remoteinputs.c:119`, `:122` | If the dead zone reaches the end of the calibrated range, the end of the stick gives 0 divided by 0. That value goes to the board, and the remote no longer turns off by itself. If the dead zone goes past the end, that side gives full speed or the wrong direction. Only a calibration with a stick that hardly moves can lead there | A side without a range gives neutral. All other calibrations give the same bits as before. [Details](areas/input.md#a-calibration-without-a-range) |
| **A new screen rotation needs a restart** | `components/slint/src/slint-esp.cpp:1023` | The function only knows two pixel formats, and the firmware uses a third one since #352. The setting is saved, but the picture does not turn | Picture and touch turn at once. [Details](areas/display.md#screen-rotation) |
| **Paired boards or the stick calibration can get lost** | ESP-IDF, `nvs_flash/src/nvs_page.cpp:819` | If the battery fails in one short moment of a save, the next start deletes both the old and the new record. Seen on a PC with the original library | The old or the new record stays. The format is the same, in both directions. [Details](areas/store.md#power-loss-during-a-save) |

Two more findings:

- **The 410 x 502 board (waveshare) cannot show 90° and 270° in C++**, not even after a restart: the picture is wider than the panel,
  and a part of the panel is never drawn. In Rust the window turns with the panel, so the pages have 502 x 410 pixels.
- **An unlucky power loss is only safe if the Rust firmware starts next.** If the power fails while Rust saves, and the C++ firmware is flashed
  before Rust has started once, C++ still deletes both records. The same fix in C++ would close that gap.

## Please decide

These are kept, or kept in part. A fix changes what the remote does, so it is your decision.

| Bug | Where | Effect | In the port |
| --- | --- | --- | --- |
| **A Bluetooth board that offers no way to write looks connected** | `modules/transport/src/comms_ble.c:198` | The telemetry works, but the board never gets the stick. Only a board with a damaged Bluetooth service does that | Kept |

## Fixed in C++ since then

The port has the same fixes and their tests.

| Bug | Fix |
| --- | --- |
| A failed stick reading kept the last stick value for as long as the error lasted | #430: held for 200 ms, then neutral until a reading succeeds |
| The log contained the Wi-Fi password | #431: saved text is no longer logged. Network names still are |
| "Delete" could start pairing after a failed change of the radio | #432: the question sets its own actions each time |
| Two quick taps could name one board and delete the other | #432: the question keeps the number of its board |

## Kept, with little effect

No decision is needed.

| Bug | Where | Effect |
| --- | --- | --- |
| The last sound frequency is stored in two places | `src/remote/buzzer.c:78`, `:137` | After a change between a melody and a single tone, the first tone can have the wrong pitch |
| Low tones and dimming of the button light share a clock | `src/remote/buzzer.c:86`, `src/remote/powermanagement.c:256` | Tones below 77 Hz fail while the light is dimmed |
| A failed calibration of the vibration chip counts as success | `src/haptic/drv2605/haptic_driver_drv2605.cpp:202` | Vibration stays off, and the only sign is a line in the log |
| A pairing code above 2,147,483,647 shows as a negative number | `src/ui/pairing_feedback.cpp:8` | The number differs from the one that the board shows |
| The message "Receiver API version too low" cuts the version to 8 bits | `src/remote/pairing.c:71` | Version 257 would be logged as 1. The check itself is right |
| The list of pins that a user can choose leaves out 33 to 37 on every board | `src/remote/remoteinputs.c:524` | Boards with the smaller PSRAM could use them |
| A failed reading of the motion sensor looks like a tap | `src/imu/qmi8658/imu_driver_qmi8658.cpp:222` | A read error gives 255, in which the bit for "tap" is set. Only a double tap has an effect, it restarts the auto-off time |
| The IMU page has no name for a double tap | `src/screens/imu_calibration_screen.cpp:53` | It shows "Unknown" |
| The Wi-Fi page uses a long dash that its font does not have | `src/screens/wifi_screen.cpp:365` | "8–63 password bytes" shows a gap |
| A gesture function can be in the list twice | `src/remote/imu.c:31` | It would run twice for one gesture. Needs an order of screens that does not occur today |
| The battery of the remote reads 4844 mV when the charger chip does not answer | `src/charge/sy6970/charge_driver_sy6970.cpp:253` | 100 % instead of "unknown" |
| `setSysPowerDownVoltage` writes the wrong bits | XPowersLib, called at `src/charge/sy6970/charge_driver_sy6970.cpp:155` | Turns on the 5 V output for a moment. The next call turns it off |
| Touch controllers stay awake in deep sleep | `src/display/panel.cpp:305` | None of the drivers has a sleep function. Costs some battery, not measured |
| The header of the GC9A01 names a clock that is not used | `src/display/gc9a01/display_driver_gc9a01.h:10` | The display runs at 80 MHz, not at 20 MHz |
| `BAT_ADC_F` has two defaults, 3 and 0 | `src/charge/adc/charge_driver_adc.c:12`, `.h:14` | The 3 never counts. A new board without the setting would read 0 V. All boards today set it |
| A smart terminal gets the simple console on USB | ESP-IDF, started at `src/remote/console.c:433` | The question to the terminal goes out before USB can read. Costs 500 ms, and the answer ends up in front of the first command |
| The console drops all letters that are not ASCII in simple mode | ESP-IDF, `linenoise` | They cannot be typed. The web tool sends them in another way |
| A Bluetooth link that ends in its first two round trips is not tried again | `modules/transport/src/comms_ble.c:408` | The user has to connect again, or wait 30 s |
| If the user changes the board while a Bluetooth link starts, the link to the old board is accepted | `modules/transport/src/comms_ble.c:366` | The gap is short |
| After a failed change between ESP-NOW and Bluetooth, the new driver stays selected | `modules/transport/src/comms.c:120` | The next try does not change back first |
| A Bluetooth connection right after a disconnection can wait 2 s | `modules/transport/src/comms_ble.c:275` | A delay |
| A bad `\u` in JSON can move the end of a text | cJSON | Only with a broken message |
| The CST9217 touch driver repeats the last touch after a read error | `components/esp_lcd_touch_cst9217/esp_lcd_touch_cst9217.c:120` | No board has this chip |
| "Waiting for button release before sleep..." comes every 10 ms | `src/remote/powermanagement.c:445` | Fills the log |

## Avoided

| Bug | Where | Effect in C++ | In the port |
| --- | --- | --- | --- |
| Core dumps probably do not fit | `partitions_16MB.csv:7`, `CONFIG_ESP_COREDUMP_CAPTURE_DRAM` in `sdkconfig.*` | The dump is larger than its 64 KB, so after a crash there is nothing to read. Not tried on a remote | The dump holds the stacks only, about 18 KB |
| The remote may not find its board again after Wi-Fi was used twice | `src/remote/connection.c:246` | The start of the link fails with `ESP_ERR_NO_MEM`: its task needs 3 KB of internal RAM in one piece, and the free memory is in small pieces by then. You know this one | The tasks of the board link exist from the start and need no new stack |
| A left Wi-Fi network comes back | `src/remote/wifi.c:93` | An address that arrives after "Cancel" makes the remote "connected", and it goes on reconnecting | A late address is ignored |
| Long addresses of updates are cut | `src/screens/update_screen.cpp:55` | From 256 characters on, the download fails without a reason. Today's addresses are shorter | The whole address is kept |
| A game can read freed memory | `src/screens/game_screen.cpp:255` | Only if a game gives `column` a number in place of a text | The text is copied |
| The calibration page reads the screen from another task | `src/screens/input_calibration_screen.cpp:145`, `:166` | Slint does not allow that. A wrong value for one moment is possible | Everything runs in the UI task |
| Two tasks write to the LEDs at once | `src/remote/led.c:463` | A flicker | One task owns them |
| A button can be deleted while its function runs | `components/button/iot_button.c:707` | Freed memory is used, after a change of the input pins | The task ends first |
| An unknown value in the settings blocks all saves | `modules/settings/src/settings_state.c:36` to `:59` | Only after going back to an older firmware | The value is replaced when it is read |
| A display that cannot start counts as started | `src/display/panel.cpp:197` | The remote runs with a dark display | It restarts, as for all other errors of the display |
| `help` and command hints use freed memory | ESP-IDF, `components/console` | Only with a smart terminal | Not ported |
| Pasted text can get lost on USB | ESP-IDF, USB driver | Its buffer has 256 bytes | The computer waits |

## Functions that nothing calls

`vehicle_monitor_deinit` (`src/remote/vehicle_state.c:134`), `display_deinit` (`src/display/slint_display.cpp:354`), and the cleanup
after `vTaskDelete` at the end of the event loop (`components/slint/src/slint-esp.cpp:972`). The port leaves them out.

## Tests and documents of the C++ project

- `tests/dma` and `tests/test_stats_dimming.py` do not compile any more. No CI job runs them. The port has tests for both subjects.
- `docs/simulator.md:188` says that the letters of a key change within 800 ms. The code takes 1 s (`keypad.h:71`).
- `mklittlefs` of PlatformIO writes an older version of the file system format. After the first write by a remote, it can no longer read
  the partition. Reading in the other direction works.

`gpio_detection.c` leaves out pins 0 and 3 for the wake from deep sleep. The comment there says that this is on purpose.
