# Features of the C++ firmware

This list is the checklist of the port. It was made from the C++ source at commit `330bb41e`
(firmware 0.11.7) without looking at the Rust code, and is level with master `3bb5dd87` (firmware 0.12.1,
ESP-IDF 6.1.1, Slint 1.20.1). Between the two, `firmware/` changed the menu (row 20.8) and what happens after failed
stick readings (row 12.3), saved text is no longer logged, and "Delete" on the boards page keeps its own actions. Paths without a leading folder such as `docs/`
are relative to `firmware/`. The last column names the Rust file, and
the difference if there is one. Paths there are relative to `firmware/`.

A ticked box means: a reviewer or a test compared the Rust code with the C++ code and found the same behaviour, or a
difference that is named in the row. [CHOICES.md](CHOICES.md) explains those with an effect. It does not mean that somebody saw the feature work on a remote. The
tests on a remote are in `HARDWARE_TESTS.md`.

859 rows are ticked, 1 is open: 28.11.

| Part | Ticked | Open |
| --- | --- | --- |
| 1. Tasks and timers | 50 | 0 |
| 2. Boot | 24 | 0 |
| 3. Board configuration | 9 | 0 |
| 4. Partitions and flash | 6 | 0 |
| 5. Settings in NVS | 29 | 0 |
| 6. Settings console fields | 10 | 0 |
| 7. Console | 27 | 0 |
| 8. Diagnostics | 6 | 0 |
| 9. Protocol | 15 | 0 |
| 10. Radio drivers | 17 | 0 |
| 11. Connection and pairing | 18 | 0 |
| 12. Inputs | 18 | 0 |
| 13. Power, sleep and wake | 20 | 0 |
| 14. Charging | 14 | 0 |
| 15. Haptics, IMU, LED, buzzer | 26 | 0 |
| 16. Display and touch | 16 | 0 |
| 17. Slint platform loop | 11 | 0 |
| 18. Screens: shared behaviour | 18 | 0 |
| 19. Screen: ride statistics | 15 | 0 |
| 20. Screen: menu | 9 | 0 |
| 21. Screen: settings | 4 | 0 |
| 22. Screen: input calibration | 7 | 0 |
| 23. Screen: pairing and boards | 7 | 0 |
| 24. Screen: about and extras | 8 | 0 |
| 25. Screen: charge | 6 | 0 |
| 26. Screen: IMU calibration | 5 | 0 |
| 27. Screen: update and OTA | 10 | 0 |
| 28. Screen: Wi-Fi | 10 | 1 |
| 29. Games | 16 | 0 |
| 30. Crash handling | 7 | 0 |
| 31. Test mode and tools | 9 | 0 |
| 32. Every named constant | 259 | 0 |
| 33. Every wait and timer with a number | 66 | 0 |
| 34. Every UI timer and animation | 35 | 0 |
| 35. Log tags | 52 | 0 |

## 1. Tasks and timers

Every loop, timer and interrupt of the C++ firmware, with its timing. The audit checks each one against the
Rust code. "PSRAM" means that the stack is static and lives in PSRAM. "Watchdog" means that the task is
subscribed to the task watchdog. `vTaskDelay(n)` ends at the n-th tick after the call; one tick is 1 ms.
"New home" is the executor of `ARCHITECTURE.md` where the work runs. It is the plan, not a finding.

| Done | ID | Task or timer | C++ | Period or wake-up | Priority, core, stack in bytes | Start and stop | New home | Rust location / status |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| [x] | 1.1 | `main` (`app_main`) | `src/main.c:65` | runs once; feeds the watchdog between steps | prio 1, core 0, 8192. Watchdog | Starts at boot. Leaves the watchdog, logs "Boot complete", ends | boot code before and at the start of the executors (`boot::app_main`) | `crates/app/src/boot.rs` |
| [x] | 1.2 | `imu_init` | `src/main.c:117` | runs once | prio 1, any core, 4096 | Runs next to `display_init`. `app_main` waits up to 5000 ms, else restart. Direct call if the task cannot be created | `System`, joined with the display start | `crates/app/src/boot.rs` |
| [x] | 1.3 | `panel_init` | `src/display/slint_display.cpp:322` | runs once | prio 1, any core, 4096 | Runs next to `haptic_init`. `display_init` waits up to 5000 ms, else restart. Direct call as fallback | `System` or `Ui`, joined with the haptic start | `crates/screens/src/display/slint_display.rs` |
| [x] | 1.4 | `slint_event_loop` | `src/display/slint_display.cpp:335` | waits for an event, a timer or a frame; at most 60 FPS | prio 20, core 1, 32768 internal. Watchdog, fed by a Slint timer every 500 ms | `display_init` starts it and waits up to 5000 ms for the first frame, else restart. Never ends in normal use | `Ui` | `crates/screens/src/display/slint_display.rs` |
| [x] | 1.5 | `slint_input_task` | `src/display/slint_display.cpp:344` | `vTaskDelay(30)` | prio 20, core 0, 2048 | Starts after the event loop. Never ends | `Control`: `input_router_poll_stick` also opens the gate that lets the stick reach the board. FPS overlay: `System` or `Ui` | `crates/screens/src/display/slint_display.rs` |
| [x] | 1.6 | `orchestrator` | `src/remote/orchestrator.c:36` | 20 ms until the splash is gone, then `console_init`, then 250 ms | prio 1, any core, 4096 PSRAM | Last step of the boot. Never ends | `System` | `crates/app/src/tasks.rs` |
| [x] | 1.7 | `power_management_task` | `src/remote/powermanagement.c:678` | `vTaskDelay(100)`; reads the charger every 1000 ms and on each interrupt of the PMU | prio 2, any core, 3072. Watchdog | End of `power_management_init`. Never ends; it runs the power-off itself | `System` | `crates/services/src/powermanagement.rs` |
| [x] | 1.8 | `radio-session` | `src/remote/radio_session.c:160` | waits for a request; queue of 4, a full queue refuses the request | prio 4, any core, 4096 internal (flash writes) | `radio_session_init`. Never ends | `System`, flash and driver work on `Worker` | `crates/services/src/radio_session.rs` |
| [x] | 1.9 | `connection_task` | `src/remote/connection.c:246` | `vTaskDelay(20)` | prio 20, core 0, 3072. Watchdog | `connection_start`. `connection_deinit` sets a flag and waits up to 200 x 5 ms; after that `ESP_ERR_TIMEOUT`, never killed | `Control` | `crates/control/src/connection.rs` |
| [x] | 1.10 | `transmitter_task` | `src/remote/transmitter.c:260` | 20 ms from loop start to loop start: `vTaskDelay(20 - elapsed)`, else 1 tick. 5 ms after a failed ESP-NOW send while connected | prio 20, core 0, 4096. Watchdog | `transmitter_start`. `transmitter_deinit`: flag, up to 200 x 5 ms, never killed; then the send callback is removed | `Control` | `crates/control/src/transmitter.rs` |
| [x] | 1.11 | `receiver_task` | `src/remote/receiver.c:315` | `vTaskDelay(5)` after every turn, also after a packet: at most one packet per 5 ms | prio 20, core 0, 4096. Watchdog | `receiver_start`. `receiver_deinit`: receive callback off, flag, up to 200 x 5 ms, never killed; then the queue is emptied and deleted | `Control` | `crates/control/src/receiver.rs` |
| [x] | 1.12 | `thumbstick_task` | `src/remote/remoteinputs.c:271` | 10 ms from loop start to loop start: `vTaskDelay(10 - elapsed)`, else 1 tick | prio 20, core 0, 3072. Watchdog | `thumbstick_init`, only with a stick axis. `thumbstick_stop` (new input pins): flag, up to 100 x 10 ms, then killed; both axes become 0 | `Control` | `crates/control/src/remoteinputs.rs` |
| [x] | 1.13 | `led_task` | `src/remote/led.c:440` | `vTaskDelay(10)` | prio 2, any core, 2048 PSRAM | `led_init`. `led_deinit` kills it, switches the LEDs off, waits 10 ms, frees the RMT channel | `System` | `crates/services/src/led.rs` |
| [x] | 1.14 | `buzzer_task` | `src/remote/buzzer.c:334` | `vTaskDelay(50)`, or 10 while a sequence plays | prio 2, any core, 1024 PSRAM | `buzzer_init`. `buzzer_deinit` stops the tone, kills it, stops the tone again | `System` | `crates/services/src/buzzer.rs` |
| [x] | 1.15 | `monitor_task` | `src/remote/vehicle_state.c:129` | `vTaskDelay(100)`; no wait in the turn that changes the alert level | prio 5, any core, 4096 PSRAM | `vehicle_monitor_init`. Never ends (`vehicle_monitor_deinit` has no caller) | `System` | `crates/services/src/vehicle_state.rs` |
| [x] | 1.16 | `imu_task` | `src/remote/imu.c:140` | `vTaskDelay(50)` after each read | prio 2, any core, 4096 PSRAM | `imu_init`. `imu_deinit`: flag, up to 100 x 10 ms, then killed; then the driver is closed | `System` | `crates/services/src/imu.rs` |
| [x] | 1.17 | `ble_rssi_poll` | `modules/transport/src/comms_ble.c:675` | 1000 ms, slept as 10 x 100 ms | prio 2, any core, 3072 PSRAM | Only while BLE is up. Flag, up to 100 x 10 ms, never killed; stops before the host does | `Bluetooth`, prio 21 | `crates/control/src/comms_ble.rs` |
| [x] | 1.18 | `nimble_host` | `modules/transport/src/comms_ble.c:671` | waits for events | prio 21, core 0, 4096 | `ble_driver_init` / `ble_driver_deinit` | `Bluetooth`, prio 21, core 0 (`trouble-host`) | `crates/hal/src/ble.rs`, `crates/control/src/comms_ble.rs`. Malformed ATT packets are dropped before they reach the stack |
| [x] | 1.19 | `calibration_task` | `src/screens/input_calibration_screen.cpp:208` | `vTaskDelay(30)` | prio 2, any core, 4096 | Enter hook of the Inputs screen; ends when the screen is not active | `System`, results to `Ui` | `crates/screens/src/screens/input_calibration_screen.rs` |
| [x] | 1.20 | `imu_calibration_task` | `src/screens/imu_calibration_screen.cpp:204` | `vTaskDelay(50)` | prio 2, any core, 3072 | Enter hook of the IMU screen; ends when the screen is not active | `System`, results to `Ui` | `crates/screens/src/screens/imu_calibration_screen.rs` |
| [x] | 1.21 | `update-task` | `src/screens/update_screen.cpp:366` | `vTaskDelay(100)` between steps | prio 5, any core, 8192 | Starts when the radio session has begun; leaves when the screen closes; then `restore_radio` | `System` for the steps, `exec::run_blocking` for TLS and flash | `crates/net/src/update.rs`. The steps wait for events, not for a poll of 100 ms |
| [x] | 1.22 | `wifi-page` | `src/screens/wifi_screen.cpp:220` | waits for a request, 1000 ms at most, then refreshes the status | prio 4, any core, 6144 | Starts after the first scan or connect; leaves when the session changes; then `restore_radio` | `System`; saving on `Worker` | `crates/screens/src/screens/wifi_screen.rs` |
| [x] | 1.23 | `test_mode_task` | `src/remote/test_mode.c:77` | 5000 ms once, then `vTaskDelay(15)` | prio 5, any core, 4096 | Only with `TEST_MODE`. Never ends | `System` | `crates/control/src/test_mode.rs` |
| [x] | 1.24 | Console REPL | `src/remote/console.c:383` | waits for input; command line up to 2048 bytes | prio 2, any core, 6144 | Only with a USB host and 9216 bytes of free heap in one block; tried again every 250 ms | `System`; commands that write flash on `Worker` | `crates/services/src/console.rs` |
| [x] | 1.25 | Background operations (saves, scans, game loading) | `src/utilities/ui_operation.cpp:47` | one at a time, in order | on the `radio-session` task | Started by the UI | `Worker` | `crates/screens/src/ui_operation.rs` |
| [x] | 1.26 | PSRAM stacks fall back to an internal stack when PSRAM is short | `modules/support/include/utilities/psram_task.h:26` |  |  |  | not needed: async tasks have no stack of their own | `crates/hal/src/esp/task.rs`. Not needed |
| [x] | 1.27 | Button driver timer (`esp_timer`) | `components/button/iot_button.c:699` | 5 ms, periodic; debounce 2 turns, short press 180 ms, long press 1000 ms, hold repeat 20 ms | `esp_timer` task: prio 22, core 0 | `buttons_init`; stopped by `buttons_deinit` when no button is left | `System` | `crates/core/src/button.rs` |
| [x] | 1.28 | `double_hold` (`esp_timer`) | `src/remote/remoteinputs.c:359` | 400 ms, once | `esp_timer` task | Armed on a press within 180 ms after a release; the release disarms it | part of the button task | `crates/control/src/remoteinputs.rs` |
| [x] | 1.29 | `led_startup_off` (`esp_timer`) | `src/remote/led.c:287` | 3000 ms, once | `esp_timer` task | Startup callback; deletes itself | part of the LED task | `crates/services/src/led.rs` |
| [x] | 1.30 | DRV2605 calibration (`esp_timer`) | `src/haptic/drv2605/haptic_driver_drv2605.cpp:142` | 100 ms, once. `haptic_driver_init` polls the result every 20 ms, 300 ms at most | `esp_timer` task | `drv2605_init` | part of the haptic start | `crates/drivers/src/drv2605.rs` |
| [x] | 1.31 | `SleepTimer` (`esp_timer`) | `src/remote/sleep_timer.c:53` | auto-off time, once; 0 means off | `esp_timer` task | Every `reset_sleep_timer` arms it again. It only sets the shutdown flag; the power task acts on it | `System` | `crates/services/src/sleep_timer.rs` |
| [x] | 1.32 | `ble_reconnect` (`esp_timer`) | `modules/transport/src/comms_ble.c:88` | 500 ms after a lost link, 2000 ms for later tries, once | `esp_timer` task, then the BLE host | Stopped first in `ble_driver_deinit`, deleted after the host has stopped | part of the BLE task | `crates/control/src/comms_ble.rs` |
| [x] | 1.33 | `reconnect_timer` (`xTimer`) | `src/remote/wifi.c:183` | 5000 ms, once | FreeRTOS timer task: prio 1 | Armed after a lost or failed join with auto-reconnect; stopped on an IP address and in `wifi_uninit` | part of the Wi-Fi manager | `crates/net/src/wifi.rs` |
| [x] | 1.34 | `wdt_feed_timer` (Slint) | `src/display/slint_display.cpp:178` | 500 ms | UI task | While the event loop runs | `Ui` | `crates/screens/src/display/slint_display.rs` |
| [x] | 1.35 | `dispatch_timer` (Slint) | `src/utilities/ui_operation.cpp:111` | 100 ms, once: the overlay is drawn before the work starts | UI task | `ui_operation_start` | `Ui` | `crates/screens/src/ui_operation.rs` |
| [x] | 1.36 | `dismiss_timer` (Slint) | `src/utilities/ui_operation.cpp:94` | rest of 500 ms, once: shortest time of the overlay | UI task | `ui_processing_end` | `Ui` | `crates/screens/src/ui_operation.rs` |
| [x] | 1.37 | `quiet_timer` (Slint) | `src/utilities/ui_operation.cpp:121` | 750 ms after the last change, once | UI task | `ui_save_quietly`; flushed before an operation and a shutdown | `Ui`, the save on `Worker` | `crates/screens/src/ui_operation.rs` |
| [x] | 1.38 | PMU interrupt | `src/remote/powermanagement.c:92` | falling edge; queue of 1, a full queue drops the event | interrupt, read by the power task every 100 ms | End of `power_management_init` | `System`: `gpio::wait_for_edge` | `crates/services/src/powermanagement.rs` |
| [x] | 1.39 | Touch interrupt | `components/slint/src/slint-esp.cpp:58` | each edge; while touched also each turn of the loop; every 20 ms on boards without the line | interrupt, wakes the UI task | Start of the event loop | `System` or `Ui` | `crates/screens/src/display/event_loop.rs` |
| [x] | 1.40 | End of a panel transfer | `src/display/slint_display.cpp:278` | counts up to the number of chunk buffers | interrupt | `panel_init` | `Ui` | `crates/screens/src/display/slint_display.rs` |
| [x] | 1.41 | Received radio packet | `src/remote/receiver.c:38` | queue of 10; when full the oldest packet is dropped | Wi-Fi task (prio 23, core 0) or BLE host | From `receiver_start` to `receiver_deinit` | radio driver to `Control` | `crates/control/src/receiver.rs` |

### Order of shutdown and restart

| Done | ID | Sequence | C++ | Steps in this order | Rust location / status |
| --- | --- | --- | --- | --- | --- |
| [x] | 1.42 | Power off (`enter_sleep_internal`, power task) | `src/remote/powermanagement.c:425` | 1. connection state to DISCONNECTED, so the transmitter stops sending (stick and radio tasks go on running). 2. power button unbound. 3. 750 ms haptic alert, unless feedback is suppressed. 4. `display_off`. 5. LED effect off. 6. wait for the button release, polled every 10 ms. 7. 1000 ms, unless feedback is suppressed. 8. `imu_deinit`. 9. `haptic_deinit`. 10. `led_deinit`. 11. `buzzer_deinit`. 12. last charger read (boards with a PMU interrupt). 13. `charge_driver_deinit`. 14. shipping mode only: write, 500 ms, restart if still powered. 15. ACC1 off, ACC2 off. 16. wake sources, pad holds, wake sampler. 17. deep sleep. | `crates/services/src/powermanagement.rs` |
| [x] | 1.43 | Board radio pause (`stop_workers`) | `src/remote/radio_session.c:27` | 1. `connection_deinit`. 2. `transmitter_deinit`. 3. `receiver_deinit`. The first error ends the sequence. | `crates/services/src/radio_session.rs` |
| [x] | 1.44 | Board radio start (`start_workers`) | `src/remote/radio_session.c:36` | 1. `receiver_start`. 2. `transmitter_start`. 3. `connection_start`. | `crates/services/src/radio_session.rs` |
| [x] | 1.45 | Wi-Fi begins (`begin_session`) | `src/remote/radio_session.c:63` | 1. remember transport and reconnect wish. 2. `stop_workers`. 3. auto-reconnect off, state DISCONNECTED. 4. `comms_prepare_wifi`. 5. 20 ms. 6. `wifi_init` (it waits 100 ms first). | `crates/services/src/radio_session.rs`. See 1.46 for a failed driver start |
| [x] | 1.46 | Wi-Fi ends (`end_session`) | `src/remote/radio_session.c:83` | 1. `stop_workers`. 2. auto-reconnect off, state DISCONNECTED. 3. `wifi_uninit`. 4. `comms_deinit` if still up. 5. Wi-Fi driver stopped and freed if still up. 6. 20 ms. 7. transport selected again. 8. `comms_init`. 9. `start_workers`. 10. auto-reconnect restored, reconnect if it was connected. | `crates/services/src/radio_session.rs`, `crates/hal/src/esp/wifi_core.rs`. A failed start is cleaned up and a failed stop is tried again, as in C++. The driver part was compared by reading only |
| [x] | 1.47 | Transport change (`connection_switch_comms_mode`) | `src/remote/connection.c:198` | 1. `connection_deinit`. 2. state DISCONNECTED. 3. `transmitter_deinit`. 4. `receiver_deinit`. 5. `comms_select_driver`. 6. `comms_init`, once more after a cleanup. 7. receiver, transmitter, connection start. | `crates/control/src/connection.rs` |
| [x] | 1.48 | BLE off (`ble_driver_deinit`) | `modules/transport/src/comms_ble.c:686` | 1. shutdown flag, new session number, no target. 2. reconnect timer stopped. 3. wait for the host queue lock, 1000 ms at most. 4. wait for the send lock, 1000 ms at most. 5. RSSI poll ends. 6. link terminated, 100 ms. 7. connection attempt and scan cancelled. 8. host stopped, 3 tries 100 ms apart. 9. controller freed. 10. timer deleted. | `crates/control/src/comms_ble.rs` |
| [x] | 1.49 | Factory reset (`radio_session_reset_settings`) | `src/remote/radio_session.c:45` | 1. `stop_workers`. 2. charge profile saves off. 3. settings erased. 4. on an error: saves on, 20 ms, `start_workers`. 5. restart. | `crates/services/src/radio_session.rs` |
| [x] | 1.50 | New input pins | `src/remote/remoteinputs.c:796` | 1. `thumbstick_stop`. 2. `buttons_deinit`. 3. pins that are no longer used are released. 4. calibration of a moved axis reset, new values published. 5. `buttons_init`. 6. `thumbstick_start`. | `crates/control/src/remoteinputs.rs` |

### Where the C code blocks a control task

These places need care, because the new `Control` executor must not wait for flash:

- `connection_task` calls `save_pairing_data()` after a connect on a new channel (`src/remote/connection.c:119`, `:138`).
- `receiver_task` calls it for a new vehicle type and at the end of pairing (`src/remote/receiver.c:145`, `src/remote/pairing.c:66`).
- `connection_task`, `receiver_task` and `transmitter_task` wait for the channel lock, 1000 ms at most
  (`src/remote/receiver.c:200`). When it stays busy the C code goes on without the lock or skips the step.
- `thumbstick_task` calls `reset_sleep_timer()`, which takes a lock (`src/remote/remoteinputs.c:235`).

Decisions: the pairing saves change the values in RAM first and write them on `Worker` later, in the same
order. Navigation with the stick runs on `Control`, because it opens the gate to the board.

## 2. Boot

Order matters. Each row is one step of app_main.

| Done | ID | Feature | C++ | Rust location / status |
| --- | --- | --- | --- | --- |
| [x] | 2.1 | Log level overrides: FT5x06, CST816S, i2c.master and lcd_panel.io.i2c off; five PUBREMOTE display/IMU tags at error; NimBLE at warning | `src/main.c:42` | `crates/app/src/boot.rs` |
| [x] | 2.2 | Diagnostic log capture starts before anything else logs | `src/main.c:67` | `crates/app/src/boot.rs` |
| [x] | 2.3 | app_main subscribes to the task watchdog (5 s) and feeds it between steps | `src/main.c:72` | `crates/app/src/boot.rs` |
| [x] | 2.4 | RTC pad holds from deep sleep are released first | `src/main.c:77` | `crates/app/src/boot.rs` |
| [x] | 2.5 | ACC2 rail off, ACC1 rail on | `src/main.c:83` | `crates/app/src/boot.rs` |
| [x] | 2.6 | GPIO ISR service, then I2C | `src/main.c:85` | `crates/app/src/boot.rs` |
| [x] | 2.7 | Settings are loaded before the inputs so stored pins apply | `src/main.c:87` | `crates/app/src/boot.rs` |
| [x] | 2.8 | Wake sampler result is read before the button pin becomes a digital input | `src/main.c:88` | `crates/app/src/boot.rs`, `crates/hal/src/esp/sleep.rs`. The wake pins are read before `esp_hal::init` |
| [x] | 2.9 | 50 ms from power-on of the rails to the first use of a peripheral | `src/main.c:90` | `crates/app/src/boot.rs` |
| [x] | 2.10 | Early wake check: go back to sleep before accessories start | `src/main.c:91` | `crates/app/src/boot.rs` |
| [x] | 2.11 | ADC units, buzzer, LED, power management | `src/main.c:92` | `crates/app/src/boot.rs` |
| [x] | 2.12 | Display bring-up starts before the haptic driver and finishes after it | `src/main.c:100` | `crates/app/src/boot.rs` |
| [x] | 2.13 | Startup feedback (sound and LED pulse) | `src/main.c:104` | `crates/app/src/boot.rs` |
| [x] | 2.14 | ACC2 rail to 20 % PWM | `src/main.c:106` | `crates/app/src/boot.rs` |
| [x] | 2.15 | Thumbstick init, then LittleFS mount | `src/main.c:113` | `crates/app/src/boot.rs` |
| [x] | 2.16 | IMU and display start in parallel; each has a 5 s limit, then the firmware aborts | `src/main.c:123` | `crates/app/src/boot.rs` |
| [x] | 2.17 | Radio choice follows the default board, ESP-NOW without one | `src/main.c:138` | `crates/settings/src/records.rs` |
| [x] | 2.18 | Radio session worker, transport, connection, receiver, transmitter in this order | `src/main.c:140` | `crates/app/src/boot.rs`, `crates/services/src/radio_session.rs` |
| [x] | 2.19 | Orchestrator last, then the UI leaves the splash | `src/main.c:156` | `crates/app/src/boot.rs`. No orchestrator: the executors have run since early in the boot |
| [x] | 2.20 | Splash stays at least 300 ms after the first frame and until boot is ready; a tap cannot skip that | `src/slint/app-window.slint:469` | Shared |
| [x] | 2.21 | First frame must be on the panel before the backlight turns on | `src/display/slint_display.cpp:351` | `crates/screens/src/display/slint_display.rs` |
| [x] | 2.22 | Boot notice after a panic, task watchdog, interrupt watchdog, brownout, or failed shipping mode | `src/ui/navigation.cpp:346` | `crates/screens/src/ui/navigation.rs` |
| [x] | 2.23 | Calibration prompt "Welcome to Pubmote" on every boot until inputs are calibrated | `src/ui/navigation.cpp:363` | `crates/screens/src/ui/navigation.rs` |
| [x] | 2.24 | Default board connects automatically at boot | `src/remote/connection.c:252` | `crates/control/src/connection.rs` |

## 3. Board configuration

Values from build flags. The board crate takes them from platformio.ini.

| Done | ID | Feature | C++ | Rust location / status |
| --- | --- | --- | --- | --- |
| [x] | 3.1 | avaspark_esp32s3_touch_128: 240x240 GC9A01, CST816S (TP_INT 5, TP_RST 13), battery ADC GPIO1 x3, buzzer 21 active low, ACC1 33, LED 18, button 15, stick X 17 and Y 16, quad PSRAM, DIO flash | `platformio.ini:82` | `crates/board/build.rs` |
| [x] | 3.2 | leafblaster_esp32s3_touch_amoled_143_co5300: 466x466 CO5300 gap 6, FT3168, battery ADC GPIO4 x3, QMI8658 INT 8 inverted X and Z, button 16, stick Y 2, buzzer 45 | `platformio.ini:205` | `crates/board/build.rs` |
| [x] | 3.3 | leafblaster_esp32s3_touch_amoled_143_sh8601: same board with SH8601, no gap | `platformio.ini:211` | `crates/board/build.rs` |
| [x] | 3.4 | pingumote_esp32s3_touch_amoled_132: 466x466 CO5300 gap 8, FT3168, SY6970, PMU_INT 14, QMI8658 at 0x6B, DRV2605 EN 45, 4 LEDs on 42, ACC1 39, ACC2 46 active low, buzzer 48, button 3, stick Y 10, QIO flash | `platformio.ini:255` | `crates/board/build.rs` |
| [x] | 3.5 | waveshare_esp32s3_touch_amoled_206: 410x502 CO5300 gap 22, FT3168, AXP2101, QMI8658, button 0, square UI | `platformio.ini:265` | `crates/board/build.rs` |
| [x] | 3.6 | SHOW_FPS and SLINT_PERF_LOG switches, both off | `platformio.ini:49` | `crates/board/src/lib.rs` |
| [x] | 3.7 | Firmware version (0.12.1, from `platformio.ini`) and BUILD_ID (md5 of board, version, date; 8 hex digits) | `prebuild_hook.py:43` | `firmware/tools/build.py`. A plain `cargo build` has the ID 00000000 |
| [x] | 3.8 | Defaults when a flag is missing: colours, UI shape, LED count, polarity, API URL, battery range | `modules/config/include/config.h:4` | `crates/board/build.rs` |
| [x] | 3.9 | Package output names: board-vX.Y.Z.variant.{zip,bin,elf}, zip with bootloader, partitions, firmware.bin, firmware.elf and littlefs | `postbuild_hook.py:46` | `firmware/tools/build.py`. One more file, `.merged.bin` |

## 4. Partitions and flash

Must stay byte compatible.

| Done | ID | Feature | C++ | Rust location / status |
| --- | --- | --- | --- | --- |
| [x] | 4.1 | nvs 0x9000, 0x5000 | `partitions_16MB.csv:2` | `crates/hal/src/flash.rs` |
| [x] | 4.2 | otadata 0xE000, 0x2000 | `partitions_16MB.csv:3` | `crates/hal/src/flash.rs` |
| [x] | 4.3 | app0 0x10000, 0x6F0000 | `partitions_16MB.csv:4` | `crates/hal/src/flash.rs` |
| [x] | 4.4 | app1 0x700000, 0x6F0000 | `partitions_16MB.csv:5` | `crates/hal/src/flash.rs` |
| [x] | 4.5 | littlefs 0xDF0000, 0x200000 | `partitions_16MB.csv:6` | `crates/hal/src/flash.rs` |
| [x] | 4.6 | coredump 0xFF0000, 0x10000 | `partitions_16MB.csv:7` | `crates/hal/src/flash.rs` |

## 5. Settings in NVS

Namespace `nvs`. Every number is a U32 entry unless said otherwise. Bad or missing values fall back to the default.

| Done | ID | Feature | C++ | Rust location / status |
| --- | --- | --- | --- | --- |
| [x] | 5.1 | Namespace name | `modules/settings_store/src/settings_store.c:9` | `crates/settings/src/store.rs` |
| [x] | 5.2 | NVS is erased when it reports no free pages or a newer version | `src/remote/settings.c:390` | `crates/settings/src/records.rs` |
| [x] | 5.3 | `settings_ver`: written as 1 at boot when missing or different; older firmware tried `settings_version`, 16 characters, which NVS rejects | `src/remote/settings.c:36` | `crates/settings/src/records.rs` |
| [x] | 5.4 | `bl_level`: brightness, default 200, 10 to 255 | `src/remote/settings.c:37` | `crates/settings/src/records.rs` |
| [x] | 5.5 | `screen_rotation`: default 0, 0 to 3 | `src/remote/settings.c:39` | `crates/settings/src/records.rs` |
| [x] | 5.6 | `auto_off_time`: default 2 (5 minutes); off, 2, 5, 10, 20, 30 minutes | `src/remote/settings.c:40` | `crates/settings/src/records.rs` |
| [x] | 5.7 | `temp_units`: default 0 (Celsius) | `src/remote/settings.c:481` | `crates/settings/src/records.rs` |
| [x] | 5.8 | `distance_units`: default 0 (metric) | `src/remote/settings.c:483` | `crates/settings/src/records.rs` |
| [x] | 5.9 | `startup_sound`: default 1 (beep); off, beep, melody | `src/remote/settings.c:487` | `crates/settings/src/records.rs` |
| [x] | 5.10 | `theme_color`: default 0x2095F6, 0 to 0xFFFFFF | `src/remote/settings.c:492` | `crates/settings/src/records.rs` |
| [x] | 5.11 | `battery_display`: default 0 (percent), 1 is volts | `src/remote/settings.c:494` | `crates/settings/src/records.rs` |
| [x] | 5.12 | `sec_stat_disp`: default 0; duty, temperatures, trip | `src/remote/settings.c:498` | `crates/settings/src/records.rs` |
| [x] | 5.13 | `pocket_mode`: default 0 | `src/remote/settings.c:503` | `crates/settings/src/records.rs` |
| [x] | 5.14 | `stats_dp`: double press on the ride screen, default 1 (open menu) | `src/remote/settings.c:505` | `crates/settings/src/records.rs` |
| [x] | 5.15 | `dimming_mode`: default 0; off, 50 %, screen off, HBM raised, HBM always; unsupported modes become off | `src/remote/settings.c:509` | `crates/settings/src/records.rs` |
| [x] | 5.16 | `led_mode`: default 1 (solid); off, solid, rainbow | `src/remote/settings.c:520` | `crates/settings/src/records.rs` |
| [x] | 5.17 | `wifi_ssid` (string, up to 32 bytes) with `wifi_ssid_l` | `src/remote/settings_api.c:199` | `crates/settings/src/schema.rs` |
| [x] | 5.18 | `wifi_password` (string, up to 64 bytes) with `wifi_key_l` | `src/remote/settings_api.c:207` | `crates/settings/src/schema.rs` |
| [x] | 5.19 | `input_state`: 32-byte blob, version 1, four pins, calibration, complete marker 0x49504e31 | `src/remote/input_settings.c:53` | `crates/control/src/remoteinputs.rs` |
| [x] | 5.20 | `imu_off_x`, `_y`, `_z`: offsets times 1000 as signed values | `src/remote/settings.c:314` | `crates/settings/src/records.rs` |
| [x] | 5.21 | `imu_inv_x`, `_y`, `_z`, `imu_swap_xy`; defaults from the board flags | `src/remote/settings.c:323` | `crates/settings/src/records.rs` |
| [x] | 5.22 | `paired_count`, `default_index`, `paired_blob_ver` = 3 | `src/remote/settings.c:256` | `crates/settings/src/records.rs` |
| [x] | 5.23 | `paired_devices`: blob of 5 records (MAC, channel, secret, vehicle type); bit 7 of the channel marks BLE | `src/remote/settings.c:263` | `crates/settings/src/records.rs` |
| [x] | 5.24 | `charge_profile`: blob with version 0x43455431 and 26 x 10 cells | `src/charge/charge_time.c:22` | `crates/services/src/charge/charge_time.rs` |
| [x] | 5.25 | Game scores: `<id>_hi`, or `g` plus 7 bytes of the SHA-256 of the id when it is longer than 11 characters | `src/screens/game_screen.cpp:539` | `crates/screens/src/screens/game_screen.rs` |
| [x] | 5.26 | Stick calibration defaults: 0, 2046, 4095, deadband 10, expo 1, no inversion | `src/remote/adc.h:12` | `crates/control/src/adc.rs` |
| [x] | 5.27 | Settings changes use a field mask, so two writers do not overwrite each other | `modules/settings/include/remote/settings_state.h:24` | `crates/settings/src/state.rs` |
| [x] | 5.28 | Factory reset erases NVS on the worker, blocks pending charge profile saves, and restarts only on success | `src/remote/settings.c:307` | `crates/settings/src/records.rs` |
| [x] | 5.29 | Typed setters validate and save strings through the same path as the console | `src/remote/settings_api.c:361` | `crates/settings/src/schema.rs` |

## 6. Settings console fields

JSON keys of the `settings` command and what `save_settings` accepts. Labels, groups, descriptions and order come from the same table and must match.

| Done | ID | Feature | C++ | Rust location / status |
| --- | --- | --- | --- | --- |
| [x] | 6.1 | Descriptor table: bl_level, screen_rotation, theme_color, battery and secondary display, dimming, auto-off, pocket mode, units, startup sound, double press, LED mode | `src/remote/settings_api.c:192` | `crates/settings/src/schema.rs` |
| [x] | 6.2 | Pin fields js_x_gpio, js_y_gpio, btn1_gpio, btn1_level; -1 disables; options come from the pin masks | `src/remote/settings_api.c:208` | `crates/settings/src/schema.rs` |
| [x] | 6.3 | Read-only fields stick_*, imu_*, paired_boards (up to 5), default_board | `src/remote/settings_api.c:117` | `crates/settings/src/schema.rs` |
| [x] | 6.4 | Reply envelope: kind, version, id, fields, values, warning on one line | `src/remote/settings_api.c:660` | `crates/settings/src/schema.rs` |
| [x] | 6.5 | Save reply: kind settings_result, version, ok, error, id | `src/remote/settings_console.c:23` | `crates/services/src/settings_console.rs` |
| [x] | 6.6 | Unsupported dimming and LED options are left out but keep their numbers | `src/remote/settings_api.c:59` | `crates/settings/src/schema.rs` |
| [x] | 6.7 | Patch rules: under 2048 bytes, nesting up to 3, no NUL, no duplicate or unknown key, full check before the first write | `src/remote/settings_api.c:744` | `crates/settings/src/schema.rs` |
| [x] | 6.8 | Every error text of the patch parser | `src/remote/settings_api.c:769` | `crates/settings/src/schema.rs` |
| [x] | 6.9 | Apply order: pins, stick calibration, IMU calibration, pairing; replacing boards reconnects | `src/remote/settings_api.c:731` | `crates/settings/src/schema.rs` |
| [x] | 6.10 | Metadata is complete or rejected: any failed allocation frees everything | `src/remote/settings_api.c:433` | `crates/settings/src/schema.rs`, `crates/services/src/settings_console.rs`. Differs, documented in `docs/CHOICES.md`: without memory the remote restarts, C++ answers with an error |

## 7. Console

USB serial JTAG, prompt `pubconsole>`.

| Done | ID | Feature | C++ | Rust location / status |
| --- | --- | --- | --- | --- |
| [x] | 7.1 | Prompt text and REPL settings | `src/remote/console.c:403` | `crates/services/src/console.rs` |
| [x] | 7.2 | `help` | `src/remote/console.c:405` | `crates/services/src/console.rs` |
| [x] | 7.3 | `version`: version, variant, hardware type, build ID | `src/remote/console.c:119` | `crates/services/src/console.rs` |
| [x] | 7.4 | `diagnostics [clear]`: JSON report with build, uptime, heap and log records | `src/remote/console.c:76` | `crates/services/src/console.rs` |
| [x] | 7.5 | `render_stats` (TEST_MODE only): frame counters and heap | `src/remote/console.c:98` | `crates/services/src/console.rs` |
| [x] | 7.6 | `reboot` | `src/remote/console.c:138` | `crates/services/src/console.rs` |
| [x] | 7.7 | `shutdown` | `src/remote/console.c:155` | `crates/services/src/console.rs` |
| [x] | 7.8 | `erase`: factory reset through the worker | `src/remote/console.c:192` | `crates/services/src/console.rs` |
| [x] | 7.9 | `settings [id]` | `src/remote/console.c:202` | `crates/services/src/console.rs` |
| [x] | 7.10 | `save_settings <json> [id]` | `src/remote/console.c:211` | `crates/services/src/console.rs` |
| [x] | 7.11 | `crash`: forces a panic | `src/remote/console.c:229` | `crates/services/src/console.rs` |
| [x] | 7.12 | `coredump_info` | `src/remote/console.c:275` | `crates/services/src/console.rs` |
| [x] | 7.13 | `coredump_print`: the task and the backtrace of the saved dump | `src/remote/console.c:315` | `crates/services/src/console.rs` |
| [x] | 7.14 | `coredump_erase` | `src/remote/console.c:338` | `crates/services/src/console.rs` |
| [x] | 7.15 | `complete <prefix>`: completion list for the web tool | `src/remote/console.c:370` | `crates/services/src/console.rs` |
| [x] | 7.16 | `game format ERASE_LITTLEFS` | `modules/game_store/src/game_store.c:152` | `crates/storage/src/game_store.rs` |
| [x] | 7.17 | `game begin <id> <size> <sha256>` | `modules/game_store/src/game_store.c:161` | `crates/storage/src/game_store.rs` |
| [x] | 7.18 | `game chunk <offset> <hex>` | `modules/game_store/src/game_store.c:184` | `crates/storage/src/game_store.rs` |
| [x] | 7.19 | `game commit`: checks size, SHA-256, header and Lua syntax rules, then renames | `modules/game_store/src/game_store.c:209` | `crates/storage/src/game_store.rs` |
| [x] | 7.20 | `game remove <id>` | `modules/game_store/src/game_store.c:236` | `crates/storage/src/game_store.rs` |
| [x] | 7.21 | `game abort` | `modules/game_store/src/game_store.c:241` | `crates/storage/src/game_store.rs` |
| [x] | 7.22 | Replies `GAME OK` and `GAME ERROR <text>` | `modules/game_store/src/game_store.c:246` | `crates/storage/src/game_store.rs` |
| [x] | 7.23 | Request ids: 1 to 32 characters from [A-Za-z0-9_-] | `src/remote/settings_console.c:13` | `crates/services/src/settings_console.rs` |
| [x] | 7.24 | REPL starts only when a USB host sends SOF, after 4 equal polls, and when the largest internal block is big enough | `src/remote/console.c:484` | `crates/services/src/console.rs` |
| [x] | 7.25 | REPL stops again when the cable goes, and can start again after a failure | `src/remote/console.c:466` | `crates/services/src/console.rs` |
| [x] | 7.26 | Tab completion and hints on the console | `src/remote/console.c:452` | `crates/services/src/console.rs` |
| [x] | 7.27 | Log output stays on the console, with the same tags and texts | `src/main.c:34` | `crates/app/src/boot.rs` |

## 8. Diagnostics

| Done | ID | Feature | C++ | Rust location / status |
| --- | --- | --- | --- | --- |
| [x] | 8.1 | 16 KiB ring in PSRAM, records up to 384 bytes, counters for overwritten, truncated and dropped | `modules/support/src/diagnostic_log.c:13` | `crates/services/src/diagnostic_log.rs` |
| [x] | 8.2 | Only listed tags are captured | `modules/support/src/diagnostic_log.c:24` | `crates/services/src/diagnostic_log.rs` |
| [x] | 8.3 | Capture never waits on a busy lock; no capture without PSRAM | `modules/support/src/diagnostic_log.c:17` | `crates/services/src/diagnostic_log.rs` |
| [x] | 8.4 | Line ring with whole-record eviction | `modules/support/src/log_ring.c:4` | `crates/core/src/log_ring.rs` |
| [x] | 8.5 | DEBUG_MEMORY report: heap and task stack marks every 2 s | `modules/support/src/mem_debug.c:18` | `crates/services/src/mem_debug.rs`, `crates/app/src/tasks.rs`. It names the executors in place of the tasks |
| [x] | 8.6 | Internal RAM reserve so malloc keeps DMA memory free | `modules/support/src/internal_ram_reserve.c:8` | `crates/hal/src/esp/heap.rs` |

## 9. Protocol

Wire format shared with vesc_express/pubmote.lisp. Byte order and lengths must not change.

| Done | ID | Feature | C++ | Rust location / status |
| --- | --- | --- | --- | --- |
| [x] | 9.1 | REM_VERSION 0 | `modules/protocol/include/remote/protocol.h:11` | `crates/core/src/protocol.rs` |
| [x] | 9.2 | REM_RECEIVER_VERSION 5 | `modules/protocol/include/remote/protocol.h:12` | `crates/core/src/protocol.rs` |
| [x] | 9.3 | REM_PAIR_INIT 10 | `modules/protocol/include/remote/protocol.h:13` | `crates/core/src/protocol.rs` |
| [x] | 9.4 | REM_PAIR_BOND 11 | `modules/protocol/include/remote/protocol.h:14` | `crates/core/src/protocol.rs` |
| [x] | 9.5 | REM_PAIR_COMPLETE 12 | `modules/protocol/include/remote/protocol.h:15` | `crates/core/src/protocol.rs` |
| [x] | 9.6 | REM_SET_CORE_DATA 100 | `modules/protocol/include/remote/protocol.h:16` | `crates/core/src/protocol.rs` |
| [x] | 9.7 | REM_SET_INPUT_STATE 150; 135 is ignored on receive | `modules/protocol/include/remote/protocol.h:17` | `crates/core/src/protocol.rs` |
| [x] | 9.8 | Board data packet: 33 bytes with the secret, scaling and legacy lengths | `modules/protocol/src/protocol.c:29` | `crates/core/src/protocol.rs` |
| [x] | 9.9 | Input packet: 17 bytes, stick as 32-bit floats, buttons, secret | `modules/protocol/src/protocol.c:86` | `crates/core/src/protocol.rs` |
| [x] | 9.10 | Version packet 8 bytes, version request 5, pair response 2 | `modules/protocol/src/protocol.c:98` | `crates/core/src/protocol.rs` |
| [x] | 9.11 | Wrong secret: the packet changes nothing and does not refresh timeouts | `src/remote/commands.c:17` | `crates/control/src/commands.rs` |
| [x] | 9.12 | ESP-NOW framing: magic 169 in front | `modules/transport/src/comms.c:162` | `crates/control/src/comms.rs` |
| [x] | 9.13 | BLE framing: COMM_CUSTOM_APP_DATA 36, magic 169, inside a VESC packet | `modules/transport/src/comms.c:171` | `crates/control/src/comms.rs` |
| [x] | 9.14 | VESC packets: start bytes 2, 3, 4, CRC16, resync after bad bytes | `modules/support/src/vesc_utils.c:4` | `crates/core/src/vesc_utils.rs` |
| [x] | 9.15 | Conversions km/h, km, C to F and string escapes | `modules/support/src/conversion_utils.c:12` | `crates/core/src/conversion_utils.rs` |

## 10. Radio drivers

| Done | ID | Feature | C++ | Rust location / status |
| --- | --- | --- | --- | --- |
| [x] | 10.1 | Driver table and switching: deinit, select, init; callbacks are registered again | `modules/transport/src/comms.c:120` | `crates/control/src/comms.rs` |
| [x] | 10.2 | ESP-NOW: station mode, no power save, TX power 52, country JP channels 1 to 14, stored channel or 1 | `modules/transport/src/espnow.c:120` | `crates/control/src/espnow.rs` |
| [x] | 10.3 | ESP-NOW peers are unencrypted and added again when the channel changes | `modules/transport/src/espnow.c:264` | `crates/control/src/espnow.rs` |
| [x] | 10.4 | ESP-NOW hand-over to Wi-Fi keeps the driver buffers | `modules/transport/src/espnow.c:216` | `crates/control/src/espnow.rs` |
| [x] | 10.5 | ESP-NOW deinit refuses a new init until every step worked | `modules/transport/src/espnow.c:179` | `crates/control/src/espnow.rs`, `crates/hal/src/esp/wifi_core.rs`. The driver stays known until its stop worked |
| [x] | 10.6 | BLE central to the Nordic UART service; device name "PubRemote Client" | `modules/transport/src/comms_ble.c:656` | `crates/control/src/comms_ble.rs` |
| [x] | 10.7 | BLE scan: active, filters duplicates, accepts NUS or names with VESC, Express, PubRemote; caches 16 address types | `modules/transport/src/comms_ble.c:336` | `crates/control/src/comms_ble.rs` |
| [x] | 10.8 | BLE connection: interval 15 to 30 ms, latency 0, supervision 4 s, attempt timeout 30 s, MTU 256 preferred | `modules/transport/src/comms_ble.c:384` | `crates/control/src/comms_ble.rs` |
| [x] | 10.9 | BLE reconnect after 500 ms, then every 2 s | `modules/transport/src/comms_ble.c:44` | `crates/control/src/comms_ble.rs` |
| [x] | 10.10 | BLE drops links without NUS or without notifications | `modules/transport/src/comms_ble.c:211` | `crates/control/src/comms_ble.rs` |
| [x] | 10.11 | BLE sends a dummy PAIR_INIT once notifications are on | `modules/transport/src/comms_ble.c:142` | `crates/control/src/comms_ble.rs` |
| [x] | 10.12 | BLE RSSI read every second in its own task; +127 is ignored | `modules/transport/src/comms_ble.c:48` | `crates/control/src/comms_ble.rs` |
| [x] | 10.13 | BLE receive buffer 512 bytes, reset on overflow | `modules/transport/src/comms_ble.c:103` | `crates/control/src/comms_ble.rs` |
| [x] | 10.14 | BLE send never waits; splits by MTU minus 3; stops when the session changes | `modules/transport/src/comms_ble.c:800` | `crates/control/src/comms_ble.rs`. `Bluetooth` can send the first part before the next one is queued. Parts for an old link are dropped, as in C++. At most 6 wait, like the buffers of NimBLE; see [areas/radio.md](areas/radio.md) |
| [x] | 10.15 | BLE init waits 200 ms and retries 3 times with 400 ms | `modules/transport/src/comms_ble.c:640` | `crates/control/src/comms_ble.rs` |
| [x] | 10.16 | BLE deinit order and its 1 s limits | `modules/transport/src/comms_ble.c:686` | `crates/control/src/comms_ble.rs` |
| [x] | 10.17 | Channel byte bit 7 marks a BLE peer, low bits the address type | `modules/transport/src/comms_ble.c:997` | `crates/control/src/comms_ble.rs` |

## 11. Connection and pairing

Part of the control path.

| Done | ID | Feature | C++ | Rust location / status |
| --- | --- | --- | --- | --- |
| [x] | 11.1 | States: disconnected, connecting, connected, reconnecting | `src/remote/connection.h:13` | `crates/control/src/connection.rs` |
| [x] | 11.2 | No packet for 1 s: reconnecting | `src/remote/connection.c:26` | `crates/control/src/connection.rs` |
| [x] | 11.3 | No packet for 30 s: disconnected, and it stays so | `src/remote/connection.c:27` | `crates/control/src/connection.rs` |
| [x] | 11.4 | Connect to the default or a chosen board, disconnect, state sounds | `src/remote/connection.c:153` | `crates/control/src/connection.rs` |
| [x] | 11.5 | Receiver queue of 10 packets drops the oldest | `src/remote/receiver.c:28` | `crates/control/src/receiver.rs` |
| [x] | 11.6 | Channel hop every 200 ms over 14 channels while pairing or reconnecting; 3 s grace first | `src/remote/receiver.c:190` | `crates/control/src/receiver.rs` |
| [x] | 11.7 | Channel change under the channel mutex; the channel found again is saved for the board | `src/remote/receiver.c:211` | `crates/control/src/receiver.rs` |
| [x] | 11.8 | Transmit period TX_RATE_MS (20 ms) | `src/remote/transmitter.c:229` | `crates/control/src/transmitter.rs` |
| [x] | 11.9 | BLE transmit: at least 20 ms apart, poke every 100 ms, 100 ms back-off after a failed send | `src/remote/transmitter.c:33` | `crates/control/src/transmitter.rs` |
| [x] | 11.10 | Unchanged input is sent at least every 500 ms | `src/remote/transmitter.c:60` | `crates/control/src/transmitter.rs` |
| [x] | 11.11 | ESP-NOW failed send is repeated after a quarter period | `src/remote/transmitter.c:229` | `crates/control/src/transmitter.rs` |
| [x] | 11.12 | Version request to the receiver: 10 tries, 500 ms apart | `src/remote/transmitter.c:177` | `crates/control/src/transmitter.rs` |
| [x] | 11.13 | The stick is sent as zero unless the ride screen forwards input | `src/remote/transmitter.c:114` | `crates/control/src/transmitter.rs` |
| [x] | 11.14 | Send error log at most once a second | `src/remote/transmitter.c:35` | `crates/control/src/transmitter.rs` |
| [x] | 11.15 | Pairing: init, bond with code, complete; stores the board and makes it default | `src/remote/pairing.c:14` | `crates/control/src/pairing.rs` |
| [x] | 11.16 | Receiver API version check: at least 2, warning otherwise | `src/remote/receiver.c:134` | `crates/control/src/receiver.rs` |
| [x] | 11.17 | Radio session: stop workers, hand over to Wi-Fi, restore transport and the earlier connection | `src/remote/radio_session.c:173` | `crates/services/src/radio_session.rs` |
| [x] | 11.18 | Radio session waits in 20 ms steps and reports errors to the page | `src/remote/radio_session.c:56` | `crates/services/src/radio_session.rs` |

## 12. Inputs

Stick handling is control path: same numbers, same order.

| Done | ID | Feature | C++ | Rust location / status |
| --- | --- | --- | --- | --- |
| [x] | 12.1 | Stick read every INPUT_RATE_MS (10 ms), 12-bit ADC | `src/remote/remoteinputs.c:144` | `crates/control/src/remoteinputs.rs` |
| [x] | 12.2 | Raw value to axis: mid, deadband, min/max, expo, inversion, two decimals | `src/remote/remoteinputs.c:106` | `crates/control/src/remoteinputs.rs` |
| [x] | 12.3 | A failed ADC read keeps the last value for 200 ms, then the axis is neutral until a read succeeds | `src/remote/remoteinputs.c:190` | `crates/control/src/remoteinputs.rs`, `crates/hal/src/esp/adc.rs`. A stuck converter restarts the remote, as the interrupt watchdog does in C++ |
| [x] | 12.4 | An unused axis has no ADC channel and reads zero | `src/remote/remoteinputs.c:82` | `crates/control/src/remoteinputs.rs` |
| [x] | 12.5 | Any stick movement or press resets the sleep timer | `src/remote/remoteinputs.c:235` | `crates/control/src/remoteinputs.rs` |
| [x] | 12.6 | Button events: press, single, double, hold after a click (400 ms), long press | `src/remote/remoteinputs.c:318` | `crates/control/src/remoteinputs.rs` |
| [x] | 12.7 | Return goes out on the press edge unless a screen claimed double press | `src/remote/remoteinputs.c:339` | `crates/control/src/remoteinputs.rs` |
| [x] | 12.8 | Pin masks per board, every validation text and warning | `src/remote/remoteinputs.c:638` | `crates/control/src/remoteinputs.rs` |
| [x] | 12.9 | Live pin change: stop, reconfigure, restart; calibration reset is stored with it | `src/remote/remoteinputs.c:773` | `crates/control/src/remoteinputs.rs` |
| [x] | 12.10 | Router: a screen claims actions; claims end when the screen changes | `src/remote/input_router.c:37` | `crates/control/src/input_router.rs` |
| [x] | 12.11 | Router: engage 0.45, release 0.2 | `src/remote/input_router.c:7` | `crates/control/src/input_router.rs` |
| [x] | 12.12 | Router: first repeat 750 ms, then 500 ms | `src/ui/navigation.cpp:191` | `crates/screens/src/ui/navigation.rs` |
| [x] | 12.13 | Router: board forwarding needs one neutral stick after the claim and no pocket mode | `src/remote/input_router.c:17` | `crates/control/src/input_router.rs` |
| [x] | 12.14 | Navigation keys: up/down become Backtab/Tab on one axis, arrows on two | `src/ui/navigation.cpp:148` | `crates/screens/src/ui/navigation.rs` |
| [x] | 12.15 | Double press sends Escape (Back) | `src/ui/navigation.cpp:159` | `crates/screens/src/ui/navigation.rs` |
| [x] | 12.16 | ADC unit and channel from the GPIO; ADC1 and ADC2 units | `src/remote/adc.c:82` | `crates/control/src/adc.rs` |
| [x] | 12.17 | I2C bus 100 kHz, no internal pull-ups, shared lock, probe and register helpers | `src/remote/i2c.c:156` | `crates/services/src/i2c.rs`, `crates/hal/src/bus.rs` |
| [x] | 12.18 | Which pins can wake from deep sleep | `src/remote/gpio_detection.c:6` | `crates/core/src/gpio_detection.rs` |

## 13. Power, sleep and wake

| Done | ID | Feature | C++ | Rust location / status |
| --- | --- | --- | --- | --- |
| [x] | 13.1 | Shutdown by a one second hold, not while the board is running | `src/remote/powermanagement.c:177` | `crates/services/src/powermanagement.rs` |
| [x] | 13.2 | 10 s hold always sleeps, even when the UI hangs | `src/remote/powermanagement.c:498` | `crates/services/src/powermanagement.rs` |
| [x] | 13.3 | Auto-off timer: rearmed by input, movement, packets; 0 disables; a queued expiry is ignored after a change | `src/remote/sleep_timer.c:53` | `crates/services/src/sleep_timer.rs` |
| [x] | 13.4 | Auto-off starts the normal shutdown; board packets keep a connected remote awake | `src/remote/powermanagement.c:490` | `crates/services/src/powermanagement.rs` |
| [x] | 13.5 | Battery below 3000 mV without power: error tone, 500 ms, protection sleep. New: boards without the SY6970 turn off after 5 s | `src/remote/powermanagement.c:571` | `crates/services/src/powermanagement.rs` |
| [x] | 13.6 | Protection mode of the charger driver | `src/charge/charge_driver.c:159` | `crates/services/src/charge/charge_driver.rs` |
| [x] | 13.7 | Shutdown order: disconnect, haptic pulse, panel off, LED off, wait for release, IMU, haptic, LED, buzzer, charger, rails, holds | `src/remote/powermanagement.c:425` | `crates/services/src/powermanagement.rs` |
| [x] | 13.8 | Shutdown feedback: 750 ms haptic and up to 1 s wait | `src/remote/powermanagement.c:448` | `crates/services/src/powermanagement.rs` |
| [x] | 13.9 | Wake sources: button and PMU on EXT1; PMU on EXT0 when the button is active high | `src/remote/powermanagement.c:170` | `crates/services/src/powermanagement.rs` |
| [x] | 13.10 | PMU interrupt settles for 200 ms before it is armed | `src/remote/powermanagement.c:40` | `crates/services/src/powermanagement.rs` |
| [x] | 13.11 | RTC pads hold their level during sleep | `src/remote/powermanagement.c:301` | `crates/services/src/powermanagement.rs` |
| [x] | 13.12 | Early wake check: hold result, PMU state change, else back to sleep in silence | `src/remote/powermanagement.c:395` | `crates/services/src/powermanagement.rs`, `crates/hal/src/esp/sleep.rs` |
| [x] | 13.13 | Button wins when both sources woke the remote | `src/remote/powermanagement.c:398` | `crates/services/src/powermanagement.rs` |
| [x] | 13.14 | ULP sampler from the wake stub: 50 samples of 10 ms | `src/remote/wake_button_sampler.c:24` | `crates/services/src/wake_button_sampler.rs` |
| [x] | 13.15 | Power-on needs a 500 ms hold | `modules/config/include/config.h:16` | `crates/board/src/lib.rs` |
| [x] | 13.16 | Power reading every second or on a PMU interrupt | `src/remote/powermanagement.c:495` | `crates/services/src/powermanagement.rs` |
| [x] | 13.17 | Tones when the charger is plugged or removed | `src/remote/powermanagement.c:44` | `crates/services/src/powermanagement.rs` |
| [x] | 13.18 | Shipping mode: refuse with USB, stop, BATFET off, restart with a notice on failure | `src/remote/powermanagement.c:65` | `crates/services/src/powermanagement.rs` |
| [x] | 13.19 | ACC1 on/off, ACC2 PWM 1 kHz 8 bit, both with board polarity | `src/remote/powermanagement.c:242` | `crates/services/src/powermanagement.rs` |
| [x] | 13.20 | Rail, backlight, buzzer, LED and haptic pins are set and held through sleep | `src/remote/powermanagement.c:308` | `crates/services/src/powermanagement.rs` |

## 14. Charging

| Done | ID | Feature | C++ | Rust location / status |
| --- | --- | --- | --- | --- |
| [x] | 14.1 | Driver choice by build flag: SY6970, AXP2101, ADC only | `src/charge/charge_driver.c:12` | `crates/services/src/charge/charge_driver.rs` |
| [x] | 14.2 | SY6970 and AXP2101 init is tried 3 times with 10 ms between; only the chip ID read can fail, before anything is configured. Each failed try but the last logs a warning. ADC boards do not retry | `src/charge/charge_driver.c:28` | `crates/services/src/charge/charge_driver.rs` |
| [x] | 14.3 | Percent from voltage with the discharge curve | `src/charge/charge_driver.c:94` | `crates/services/src/charge/charge_driver.rs` |
| [x] | 14.4 | Charge states: unknown, not charging, charging, done; power and fault flags | `modules/config/include/remote/telemetry_types.h:26` | `crates/core/src/telemetry_types.rs` |
| [x] | 14.5 | SY6970: 1500 mA input, 4224 mV, 128 mA precharge, 1024 mA, watchdog 40 s, IR compensation, optional DP/DM detection | `src/charge/sy6970/charge_driver_sy6970.cpp:165` | `crates/drivers/src/sy6970.rs` |
| [x] | 14.6 | SY6970: IR compensation values per board | `src/charge/sy6970/charge_driver_sy6970.cpp:33` | `crates/drivers/src/sy6970.rs` |
| [x] | 14.7 | SY6970: logs configuration when power is present and it does not charge | `src/charge/sy6970/charge_driver_sy6970.cpp:60` | `crates/drivers/src/sy6970.rs` |
| [x] | 14.8 | SY6970: power-good read for the early wake check without touching the setup | `src/charge/sy6970/charge_driver_sy6970.cpp:43` | `crates/drivers/src/sy6970.rs` |
| [x] | 14.9 | SY6970: shipping mode register writes with read back | `src/charge/sy6970/charge_driver_sy6970.cpp:118` | `crates/drivers/src/sy6970.rs` |
| [x] | 14.10 | SY6970: snapshot for the About page (12 rows) | `src/screens/about_screen.cpp:22` | `crates/screens/src/screens/about_screen.rs` |
| [x] | 14.11 | AXP2101: 4.2 V, 1000 mA, interrupts, battery gauge | `src/charge/axp2101/charge_driver_axp2101.cpp:18` | `crates/drivers/src/axp2101.rs` |
| [x] | 14.12 | ADC battery: 3 samples 1 ms apart, factor per board | `src/charge/adc/charge_driver_adc.c:20` | `crates/services/src/charge/adc.rs` |
| [x] | 14.13 | Charge time estimate: 26 voltage and 10 current bins, 15 s settle, 10 s gap limit, 12 h session, 4 sessions of history, age 8 | `modules/charge_estimator/src/charge_estimator.c:4` | `crates/core/src/charge_estimator.rs` |
| [x] | 14.14 | Profile is saved on the worker after a complete charge only | `src/charge/charge_time.c:22` | `crates/services/src/charge/charge_time.rs` |

## 15. Haptics, IMU, LED, buzzer

| Done | ID | Feature | C++ | Rust location / status |
| --- | --- | --- | --- | --- |
| [x] | 15.1 | DRV2605 at 0x5A, LRA 170 Hz 9 ohm, 3 begin tries, enable pin | `src/haptic/drv2605/haptic_driver_drv2605.cpp:23` | `crates/drivers/src/drv2605.rs` |
| [x] | 15.2 | DRV2605 auto-calibration, checked after 100 ms by a timer | `src/haptic/drv2605/haptic_driver_drv2605.cpp:142` | `crates/drivers/src/drv2605.rs` |
| [x] | 15.3 | Patterns: click, double, triple, bump, soft buzz, strong buzz, 750 ms, 1000 ms | `src/haptic/haptic_patterns.h:4` | `crates/core/src/haptic.rs` |
| [x] | 15.4 | A pattern waits up to 300 ms for the driver | `src/haptic/drv2605/haptic_driver_drv2605.cpp:197` | `crates/drivers/src/drv2605.rs` |
| [x] | 15.5 | Haptic feedback on button press and after a hold | `src/remote/remoteinputs.c:325` | `crates/control/src/remoteinputs.rs` |
| [x] | 15.6 | QMI8658 at 0x6A or 0x6B with fallback, 4 g, 512 dps, tap detection | `src/imu/qmi8658/imu_driver_qmi8658.cpp:143` | `crates/drivers/src/qmi8658.rs` |
| [x] | 15.7 | Axis swap, inversion and offsets | `src/imu/imu_driver.c:59` | `crates/services/src/imu.rs` |
| [x] | 15.8 | Double tap resets the sleep timer | `src/remote/imu.c:87` | `crates/services/src/imu.rs` |
| [x] | 15.9 | Raise detector and its ten constants | `src/imu/raise_detector.c:7` | `crates/core/src/imu/raise_detector.rs` |
| [x] | 15.10 | Movement detector 0.2 g, two samples | `src/imu/movement_detector.c:9` | `crates/core/src/imu/movement_detector.rs` |
| [x] | 15.11 | Brightness by pose: 50 %, off, HBM raised, HBM always; none during dialogs or pocket mode | `src/imu/pose_brightness.h:7` | `crates/settings/src/dimming.rs`, `crates/screens/src/screens/stats_screen.rs` |
| [x] | 15.12 | Brightness changes at most every 500 ms; the first is immediate | `src/imu/brightness_switch.c:3` | `crates/core/src/imu/brightness_switch.rs` |
| [x] | 15.13 | DEBUG_IMU trace lines in CSV | `src/remote/imu.c:101` | `crates/services/src/imu.rs` |
| [x] | 15.14 | LED strip WS2812 over RMT 10 MHz, gamma 2.2, brightness from settings | `src/remote/led.c:32` | `crates/services/src/led.rs` |
| [x] | 15.15 | LED effects: none, solid, rainbow, pulse, fade, 200 ms transitions | `src/remote/led.c:42` | `crates/services/src/led.rs` |
| [x] | 15.16 | LED startup pulse for 3 s | `src/remote/led.c:287` | `crates/services/src/led.rs` |
| [x] | 15.17 | LED charging: amber breath 2 s, green when done, dim amber on power only; LED off stays off | `src/remote/led.c:254` | `crates/services/src/led.rs` |
| [x] | 15.18 | LED alert colours for vehicle warnings, rainbow while pairing | `src/remote/led.c:409` | `crates/services/src/led.rs` |
| [x] | 15.19 | Buzzer LEDC channel 1, 10 bit, active level per board | `src/remote/buzzer.c:28` | `crates/services/src/buzzer.rs` |
| [x] | 15.20 | Tones and sequences with an 18 ms gap; looping for games | `src/remote/buzzer.c:46` | `crates/services/src/buzzer.rs` |
| [x] | 15.21 | Startup beep 500 ms or melody of 900 ms per bar | `src/remote/buzzer.c:42` | `crates/services/src/buzzer.rs` |
| [x] | 15.22 | Startup sound setting: off, beep, melody | `src/remote/startup.c:8` | `crates/services/src/startup.rs` |
| [x] | 15.23 | Utilization alerts at 70, 80 and 90 %: soft buzz, 750 ms, 1000 ms; only critical has a tone (600 ms); LED colour | `src/remote/vehicle_state.c:12` | `crates/services/src/vehicle_state.rs` |
| [x] | 15.24 | Alerts sound only when the level rises; back to normal stops LED, haptic and buzzer | `src/remote/vehicle_state.c:110` | `crates/services/src/vehicle_state.rs` |
| [x] | 15.25 | Telemetry snapshot store and up to 16 observers | `modules/telemetry/src/stats.c:7` | `crates/control/src/stats.rs` |
| [x] | 15.26 | Observer list with removal during a call | `modules/support/src/callback_registry.c:12` | `crates/services/src/callback_registry.rs` |

## 16. Display and touch

| Done | ID | Feature | C++ | Rust location / status |
| --- | --- | --- | --- | --- |
| [x] | 16.1 | SPI2, 80 MHz on every board; the constant of 20 MHz is never used | `src/display/panel.cpp:143` | `crates/drivers/src/panel.rs`, `crates/board/build.rs` |
| [x] | 16.2 | GC9A01 init table and backlight PWM | `src/display/gc9a01/display_driver_gc9a01.c:11` | `crates/drivers/src/gc9a01.rs` |
| [x] | 16.3 | SH8601 and CO5300 init tables | `src/display/sh8601/display_driver_sh8601.c:21` | `crates/drivers/src/sh8601.rs` |
| [x] | 16.4 | Panel gap, colour inversion, mirror, read-back check | `src/display/panel.cpp:233` | `crates/drivers/src/panel.rs` |
| [x] | 16.5 | Brightness by command 0x51 with the panel lock | `src/display/panel.cpp:107` | `crates/drivers/src/panel.rs` |
| [x] | 16.6 | High brightness mode by command 0x66, on the panels that have it | `src/display/sh8601/display_driver_sh8601.c:118` | `crates/drivers/src/sh8601.rs` |
| [x] | 16.7 | Panel lock is recursive, 1 s limit | `src/display/panel.cpp:52` | `crates/drivers/src/panel.rs` |
| [x] | 16.8 | Panel off before deep sleep | `src/display/panel.cpp:297` | `crates/drivers/src/panel.rs` |
| [x] | 16.9 | Touch CST816S | `components/esp_lcd_touch_cst816s/esp_lcd_touch_cst816s.c:27` | `crates/drivers/src/cst816s.rs` |
| [x] | 16.10 | Touch FT3168 (FT5x06 driver) | `components/esp_lcd_touch_ft5x06/esp_lcd_touch_ft5x06.c:80` | `crates/drivers/src/ft5x06.rs` |
| [x] | 16.11 | Touch CST9217 | `components/esp_lcd_touch_cst9217/esp_lcd_touch_cst9217.c:38` | `crates/drivers/src/cst9217.rs` |
| [x] | 16.12 | Two transfer buffers in internal RAM of VER_RES / 30 lines, rounded to even; smaller when memory is short | `src/display/slint_display.cpp:27` | `crates/screens/src/display/slint_display.rs` |
| [x] | 16.13 | Theme sizes, colours and shape are set before the first frame | `src/ui/device_preferences.cpp:54` | `crates/screens/src/ui/device_preferences.rs` |
| [x] | 16.14 | UI watchdog: Slint timer every 500 ms | `src/display/slint_display.cpp:178` | `crates/screens/src/display/slint_display.rs` |
| [x] | 16.15 | On-screen FPS and frame split when SHOW_FPS is 1 | `src/display/slint_display.cpp:198` | `crates/screens/src/display/slint_display.rs` |
| [x] | 16.16 | Display shutdown | `src/display/slint_display.cpp:354` | Not ported: nothing calls `display_deinit` in C++ |

## 17. Slint platform loop

| Done | ID | Feature | C++ | Rust location / status |
| --- | --- | --- | --- | --- |
| [x] | 17.1 | Line renderer with one buffer per dirty rectangle, 2-pixel alignment, DMA in order | `components/slint/src/slint-esp.cpp:572` | `crates/screens/src/display/event_loop.rs` |
| [x] | 17.2 | A lost transfer is dropped after 250 ms so the loop lives on | `components/slint/src/slint-esp.cpp:590` | `crates/screens/src/display/event_loop.rs` |
| [x] | 17.3 | Touch by interrupt; 30 ms polling while a finger is down; 20/30 ms polling without an interrupt pin | `components/slint/src/slint-esp.cpp:58` | `crates/screens/src/display/event_loop.rs` |
| [x] | 17.4 | Touch points and buttons rotate with the screen | `components/slint/src/slint-esp.cpp:498` | `crates/screens/src/display/event_loop.rs` |
| [x] | 17.5 | Rotation change repaints everything | `components/slint/src/slint-esp.cpp:138` | `crates/screens/src/display/event_loop.rs` |
| [x] | 17.6 | Frame pacing to 60 FPS, and one tick for the idle task when it did not run | `components/slint/src/slint-esp.cpp:42` | `crates/screens/src/display/event_loop.rs` |
| [x] | 17.7 | Page cache for horizontal slides on square panels: two images in PSRAM, refresh every 30 ms, freed for dialogs, operations and games | `components/slint/src/slint-esp.cpp:222` | `crates/screens/src/display/event_loop.rs` |
| [x] | 17.8 | Row composition of two pages | `components/slint/include/slint-page-cache.h:13` | `crates/screens/src/display/page_cache.rs` |
| [x] | 17.9 | First-frame callback after the first flush | `components/slint/src/slint-esp.cpp:843` | `crates/screens/src/display/event_loop.rs` |
| [x] | 17.10 | Tasks are queued from any thread and run in order | `components/slint/src/slint-esp.cpp:992` | `crates/screens/src/display/event_loop.rs` |
| [x] | 17.11 | Perf log every 60 frames with SLINT_PERF_LOG | `components/slint/src/slint-esp.cpp:859` | `crates/screens/src/display/event_loop.rs` |

## 18. Screens: shared behaviour

The .slint files are shared; the rows are the logic and the behaviour users notice.

| Done | ID | Feature | C++ | Rust location / status |
| --- | --- | --- | --- | --- |
| [x] | 18.1 | Screens: splash, stats, menu, settings, pairing, input calibration, about, update, Wi-Fi, charge, IMU calibration, boards, games, game, extras, display test | `src/slint/app-window.slint:39` | `crates/screens/src/ui/navigation.rs`. Shared |
| [x] | 18.2 | Slide between screens in 250 ms on a fixed grid; none for splash and charge | `src/slint/app-window.slint:387` | Shared |
| [x] | 18.3 | Setup and teardown of a screen when it changes | `src/ui/navigation.cpp:197` | `crates/screens/src/ui/navigation.rs` |
| [x] | 18.4 | Exit guard: Wi-Fi, update, pairing and game finish their work before the page leaves | `src/ui/navigation.cpp:203` | `crates/screens/src/ui/navigation.rs` |
| [x] | 18.5 | Confirm dialog with texts, variants, optional cancel; options reset on close | `src/slint/app-window.slint:436` | `crates/screens/src/screens/wifi_screen.rs`. Shared |
| [x] | 18.6 | Notice order: operation error, boot notice, calibration prompt, confirm dialog | `src/slint/app-window.slint:952` | Shared |
| [x] | 18.7 | Escape per screen (Back, save on Settings, cancel in the keyboard) | `src/slint/app-window.slint:527` | `crates/screens/src/ui/navigation.rs`. Shared |
| [x] | 18.8 | First stick or key input only shows the focus | `src/slint/app-window.slint:516` | Shared |
| [x] | 18.9 | Focus order, no wrap, value editing with click, menu remembers its item | `src/slint/ui/navigation-focus.slint:11` | Shared |
| [x] | 18.10 | Page dots; swipe between pages | `src/slint/ui/pager.slint:56` | Shared |
| [x] | 18.11 | Drag threshold of 10 px and reversal rule | `src/slint/ui/gesture-area.slint:7` | Shared |
| [x] | 18.12 | Long press buttons: 800 ms, keyboard keys 600 ms | `src/slint/ui/app-button.slint:35` | Shared |
| [x] | 18.13 | Processing overlay: at least 500 ms, blocks input | `src/utilities/ui_operation.cpp:91` | `crates/screens/src/ui_operation.rs` |
| [x] | 18.14 | Work starts 100 ms after the overlay so it is drawn | `src/utilities/ui_operation.cpp:111` | `crates/screens/src/ui_operation.rs` |
| [x] | 18.15 | Quiet saves wait 750 ms and are flushed when the page leaves or the remote sleeps | `src/utilities/ui_operation.cpp:121` | `crates/screens/src/ui_operation.rs` |
| [x] | 18.16 | Failed saves show "Could not finish" with a text | `src/utilities/ui_operation.cpp:31` | `crates/screens/src/ui_operation.rs` |
| [x] | 18.17 | Theme colour: primary, derived text colour, HSL track images | `src/ui/color_utils.cpp:126` | `crates/screens/src/ui/color_utils.rs` |
| [x] | 18.18 | Preferences pushed to the UI: units, rotation, theme, brightness, labels | `src/ui/device_preferences.cpp:81` | `crates/screens/src/ui/device_preferences.rs` |

## 19. Screen: ride statistics

| Done | ID | Feature | C++ | Rust location / status |
| --- | --- | --- | --- | --- |
| [x] | 19.1 | Speed with one decimal under 10, whole above; km/h or mph; no minus zero | `src/screens/stats_screen.cpp:121` | `crates/screens/src/screens/stats_screen.rs` |
| [x] | 19.2 | Speed arc relative to the highest speed seen (from 40), in 256 steps | `src/screens/stats_screen.cpp:35` | `crates/screens/src/screens/stats_screen.rs` |
| [x] | 19.3 | Utilization arc: the highest of duty, phase and battery utilization, up to 100 | `modules/telemetry/include/remote/stats.h:81` | `crates/control/src/stats.rs` |
| [x] | 19.4 | Board battery in percent or volts; tap changes it and saves quietly | `src/screens/stats_screen.cpp:369` | `crates/screens/src/screens/stats_screen.rs` |
| [x] | 19.5 | Second value: duty, temperatures, trip; tap goes on and saves quietly | `src/screens/stats_screen.cpp:381` | `crates/screens/src/screens/stats_screen.rs` |
| [x] | 19.6 | Footpad halves | `src/screens/stats_screen.cpp:143` | `crates/screens/src/screens/stats_screen.rs` |
| [x] | 19.7 | Connection label, RSSI bars (animated while searching), pocket mode lock | `src/screens/stats_screen.cpp:69` | `crates/screens/src/screens/stats_screen.rs` |
| [x] | 19.8 | Board messages FLYWHEEL, TILTBACK, WHEELSLIP, UPSIDEDOWN | `src/screens/stats_screen.cpp:207` | `crates/screens/src/screens/stats_screen.rs` |
| [x] | 19.9 | Remote battery and charging sign | `src/screens/stats_screen.cpp:252` | `crates/screens/src/screens/stats_screen.rs` |
| [x] | 19.10 | Vehicle type specific status row (one wheel or other) | `src/slint/ui/status-row.slint:18` | Shared |
| [x] | 19.11 | Updates are dropped while one is waiting for the UI | `src/screens/stats_screen.cpp:84` | `crates/screens/src/screens/stats_screen.rs` |
| [x] | 19.12 | Double press opens the menu when the setting says so; in overlays it is Back | `src/screens/stats_screen.cpp:270` | `crates/screens/src/screens/stats_screen.rs` |
| [x] | 19.13 | Pull down follows the finger and opens the menu past 40 px | `src/slint/app-window.slint:600` | Shared |
| [x] | 19.14 | Brightness by pose while the page is open; restored on exit | `src/screens/stats_screen.cpp:288` | `crates/screens/src/screens/stats_screen.rs` |
| [x] | 19.15 | Raising the remote resets the sleep timer when dimming is on | `src/screens/stats_screen.cpp:316` | `crates/screens/src/screens/stats_screen.rs` |

## 20. Screen: menu

| Done | ID | Feature | C++ | Rust location / status |
| --- | --- | --- | --- | --- |
| [x] | 20.1 | Connect / Disconnect, only with a default board | `src/screens/menu_screen.cpp:96` | `crates/screens/src/screens/menu_screen.rs` |
| [x] | 20.2 | Pocket mode switch | `src/screens/menu_screen.cpp:133` | `crates/screens/src/screens/menu_screen.rs` |
| [x] | 20.3 | Dimming cycles through the supported modes | `src/screens/menu_screen.cpp:145` | `crates/screens/src/screens/menu_screen.rs` |
| [x] | 20.4 | LED mode cycles off, solid, rainbow | `src/screens/menu_screen.cpp:160` | `crates/screens/src/screens/menu_screen.rs` |
| [x] | 20.5 | Entries: Settings, Inputs, IMU, Pairing, Wi-Fi, About | `src/slint/ui/menu.slint:108` | `crates/screens/src/ui/navigation.rs`. Shared |
| [x] | 20.6 | Shutdown with confirmation | `src/screens/menu_screen.cpp:191` | `crates/screens/src/screens/menu_screen.rs` |
| [x] | 20.7 | Back returns to the ride screen | `src/screens/stats_screen.cpp:415` | `crates/screens/src/screens/stats_screen.rs` |
| [x] | 20.8 | Returning to the ride screen puts the menu back to its top and first item, also while it still scrolls | `src/slint/ui/menu.slint:37` | Shared. `crates/ui/tests/ui_gestures/main.rs` tests it |
| [x] | 20.9 | Moving the selection scrolls smoothly (Slint 1.20) | `platformio.ini:57` | The same Slint version: `Cargo.toml` |

## 21. Screen: settings

| Done | ID | Feature | C++ | Rust location / status |
| --- | --- | --- | --- | --- |
| [x] | 21.1 | Brightness, theme colour (hue, saturation, lightness), live preview | `src/screens/settings_screen.cpp:64` | `crates/screens/src/screens/settings_screen.rs` |
| [x] | 21.2 | Double press, rotation, auto-off, temperature and distance units, startup sound lists | `src/screens/settings_screen.cpp:43` | `crates/screens/src/screens/settings_screen.rs` |
| [x] | 21.3 | Back saves; a failure keeps the page with a text | `src/screens/settings_screen.cpp:155` | `crates/screens/src/screens/settings_screen.rs` |
| [x] | 21.4 | Rotation takes effect on save | `src/screens/settings_screen.cpp:51` | `crates/screens/src/screens/settings_screen.rs` |

## 22. Screen: input calibration

| Done | ID | Feature | C++ | Rust location / status |
| --- | --- | --- | --- | --- |
| [x] | 22.1 | Steps: start, centre, range, deadband, expo, inversion, done | `src/screens/input_calibration_screen.cpp:21` | `crates/screens/src/screens/input_calibration_screen.rs` |
| [x] | 22.2 | Values, position dial and rate of the task | `src/screens/input_calibration_screen.cpp:183` | `crates/screens/src/screens/input_calibration_screen.rs` |
| [x] | 22.3 | Expo slider and invert switches with live effect | `src/screens/input_calibration_screen.cpp:42` | `crates/screens/src/screens/input_calibration_screen.rs` |
| [x] | 22.4 | Cancel restores the earlier calibration | `src/screens/input_calibration_screen.cpp:282` | `crates/screens/src/screens/input_calibration_screen.rs` |
| [x] | 22.5 | Save stores pins and calibration as one record | `src/screens/input_calibration_screen.cpp:270` | `crates/screens/src/screens/input_calibration_screen.rs` |
| [x] | 22.6 | Navigation by stick is off while measuring | `src/screens/input_calibration_screen.cpp:73` | `crates/screens/src/screens/input_calibration_screen.rs` |
| [x] | 22.7 | Entry is hidden without a stick | `src/screens/../slint/ui/menu.slint:20` | Shared |

## 23. Screen: pairing and boards

| Done | ID | Feature | C++ | Rust location / status |
| --- | --- | --- | --- | --- |
| [x] | 23.1 | Boards list with Connect and Delete, delete asks first | `src/screens/boards_screen.cpp:100` | `crates/screens/src/screens/boards_screen.rs` |
| [x] | 23.2 | Deleting the connected board disconnects; the default index follows | `src/screens/boards_screen.cpp:85` | `crates/screens/src/screens/boards_screen.rs` |
| [x] | 23.3 | Pair new: ESP-NOW or BLE dialog | `src/screens/boards_screen.cpp:124` | `crates/screens/src/screens/boards_screen.rs` |
| [x] | 23.4 | Pairing code shown as a signed decimal number | `src/ui/pairing_feedback.cpp:8` | `crates/screens/src/ui/pairing_feedback.rs` |
| [x] | 23.5 | ESP-NOW pairing status texts | `src/screens/pairing_screen.cpp:78` | `crates/screens/src/screens/pairing_screen.rs` |
| [x] | 23.6 | BLE scan list, retry, errors | `src/screens/pairing_screen.cpp:84` | `crates/screens/src/screens/pairing_screen.rs` |
| [x] | 23.7 | Leaving restores the earlier board and driver | `src/screens/pairing_screen.cpp:141` | `crates/screens/src/screens/pairing_screen.rs` |

## 24. Screen: about and extras

| Done | ID | Feature | C++ | Rust location / status |
| --- | --- | --- | --- | --- |
| [x] | 24.1 | Version, type, hash; refresh every second | `src/screens/about_screen.cpp:86` | `crates/screens/src/screens/about_screen.rs` |
| [x] | 24.2 | Rows: battery, charger, memory, uptime, radio and task data | `src/screens/about_screen.cpp:98` | `crates/screens/src/screens/about_screen.rs` |
| [x] | 24.3 | Five taps on the version within 1.2 s each open Extras | `src/slint/ui/about.slint:59` | Shared |
| [x] | 24.4 | Check for updates | `src/screens/about_screen.cpp:212` | `crates/screens/src/screens/about_screen.rs`, `crates/screens/src/screens/update_screen.rs` |
| [x] | 24.5 | Factory reset with confirmation | `src/screens/extras_screen.cpp:12` | `crates/screens/src/screens/extras_screen.rs` |
| [x] | 24.6 | Shipping mode: only on SY6970 and without USB, with confirmation | `src/screens/extras_screen.cpp:25` | `crates/screens/src/screens/extras_screen.rs` |
| [x] | 24.7 | Arcade list | `src/screens/games_screen.cpp:6` | `crates/screens/src/screens/games_screen.rs` |
| [x] | 24.8 | Display and touch test: up to the controller limit of points, colours change every 5 s | `src/slint/ui/display-test.slint:39` | Shared |

## 25. Screen: charge

| Done | ID | Feature | C++ | Rust location / status |
| --- | --- | --- | --- | --- |
| [x] | 25.1 | Opens on plug-in from stats or menu, waits on other pages and while a board is connected | `src/screens/charge_screen_state.h:69` | `crates/core/src/charge_screen_state.rs` |
| [x] | 25.2 | Shows percent, Charging / Charged / Power connected, mA, time left rounded up to 5 minutes | `src/screens/charge_screen.cpp:147` | `crates/screens/src/screens/charge_screen.rs` |
| [x] | 25.3 | Dark after 30 s; tap or movement lights it again | `src/screens/charge_screen_state.h:21` | `crates/core/src/charge_screen_state.rs` |
| [x] | 25.4 | A tap while lit dismisses until the next plug-in | `src/screens/charge_screen.cpp:158` | `crates/screens/src/screens/charge_screen.rs` |
| [x] | 25.5 | Woken by the charger and unplugged again: power off | `src/screens/charge_screen_state.h:72` | `crates/core/src/charge_screen_state.rs` |
| [x] | 25.6 | Polled every 100 ms from the UI | `src/slint/app-window.slint:320` | Shared |

## 26. Screen: IMU calibration

| Done | ID | Feature | C++ | Rust location / status |
| --- | --- | --- | --- | --- |
| [x] | 26.1 | Four steps with texts, Next, Calibrate, Save | `src/screens/imu_calibration_screen.cpp:20` | `crates/screens/src/screens/imu_calibration_screen.rs` |
| [x] | 26.2 | Level calibration sets offsets and Z inversion | `src/screens/imu_calibration_screen.cpp:263` | `crates/screens/src/screens/imu_calibration_screen.rs` |
| [x] | 26.3 | Invert X, Y and swap with live values; cancel restores | `src/screens/imu_calibration_screen.cpp:188` | `crates/screens/src/screens/imu_calibration_screen.rs` |
| [x] | 26.4 | Readouts every 50 ms with orientation text | `src/screens/imu_calibration_screen.cpp:96` | `crates/screens/src/screens/imu_calibration_screen.rs` |
| [x] | 26.5 | Message without an IMU | `src/slint/ui/imu-calibration.slint:149` | Shared |

## 27. Screen: update and OTA

| Done | ID | Feature | C++ | Rust location / status |
| --- | --- | --- | --- | --- |
| [x] | 27.1 | Steps and texts: prepare, start, connect, check, choose, none, download, complete, no Wi-Fi, error, start error | `src/screens/update_screen.cpp:31` | `crates/screens/src/screens/update_screen.rs` |
| [x] | 27.2 | Release list from api.pubmote.com for this board type; only newer stable or prerelease | `src/screens/update_screen.cpp:284` | `crates/screens/src/screens/update_screen.rs` |
| [x] | 27.3 | Manifest limit 2 KiB, 15 s limit, TLS with the certificate bundle, no redirects | `modules/ota/src/update_client.c:17` | `crates/net/src/update.rs` |
| [x] | 27.4 | Only release .bin files of the project repository are accepted | `modules/ota/src/update_client.c:21` | `crates/net/src/update.rs` |
| [x] | 27.5 | Up to 10 redirects, HTTPS only, 5 s socket limit, 4 KiB blocks | `modules/ota/src/update_client.c:206` | `crates/net/src/update.rs` |
| [x] | 27.6 | Progress text "Downloading... n% a/b KB", then "Download complete Validating..." | `modules/ota/src/update_client.c:290` | `crates/net/src/update.rs` |
| [x] | 27.7 | Cancel works until validation starts | `src/screens/update_screen.cpp:72` | `crates/screens/src/screens/update_screen.rs` |
| [x] | 27.8 | Image check, then boot slot change; a bad image leaves the old one | `modules/ota/src/update_client.c:314` | `crates/net/src/update.rs` |
| [x] | 27.9 | Reboot is a user action | `src/screens/update_screen.cpp:444` | `crates/screens/src/screens/update_screen.rs` |
| [x] | 27.10 | Radio session around the page; Back restores the board connection | `src/screens/update_screen.cpp:201` | `crates/screens/src/screens/update_screen.rs` |

## 28. Screen: Wi-Fi

| Done | ID | Feature | C++ | Rust location / status |
| --- | --- | --- | --- | --- |
| [x] | 28.1 | Scan list sorted by strength, up to 40 records, one entry per name | `src/remote/wifi.c:9` | `crates/net/src/wifi.rs` |
| [x] | 28.2 | Connect limit 30 s with cancel, 5 tries, reconnect after 5 s | `src/remote/wifi.c:8` | `crates/net/src/wifi.rs` |
| [x] | 28.3 | Status with address and RSSI every second | `src/screens/wifi_screen.cpp:114` | `crates/screens/src/screens/wifi_screen.rs` |
| [x] | 28.4 | Network is saved after a good connection: name cleared, password, name | `src/screens/wifi_screen.cpp:169` | `crates/screens/src/screens/wifi_screen.rs` |
| [x] | 28.5 | Forget with confirmation | `src/screens/wifi_screen.cpp:332` | `crates/screens/src/screens/wifi_screen.rs` |
| [x] | 28.6 | Hidden network and password entry with checks | `src/screens/wifi_screen.cpp:365` | `crates/screens/src/screens/wifi_screen.rs` |
| [x] | 28.7 | Keypad: letter groups, 1 s cycle, modes abc 123 #+=, delete whole UTF-8 characters | `modules/support/include/utilities/keypad.h:9` | `crates/core/src/keypad.rs` |
| [x] | 28.8 | Password masked with Show / Hide | `src/slint/ui/keyboard.slint:26` | Shared |
| [x] | 28.9 | Back restores the board radio; a failure stays on the page | `src/screens/wifi_screen.cpp:377` | `crates/screens/src/screens/wifi_screen.rs` |
| [x] | 28.10 | Wi-Fi needs the radio mutex within 1 s | `src/remote/wifi.c:600` | `crates/net/src/wifi.rs` |
| [ ] | 28.11 | Networks that allow only WPA3 (SAE), or have "Enhanced Open" (OWE) | `sdkconfig`: `CONFIG_ESP_WIFI_ENABLE_WPA3_SAE`, `CONFIG_ESP_WIFI_ENABLE_WPA3_OWE_STA` | Open: missing. The library `libwpa_supplicant.a` of esp-radio is built without both. Networks with WPA2 and WPA3 work with WPA2. See [areas/net.md](areas/net.md) |

## 29. Games

| Done | ID | Feature | C++ | Rust location / status |
| --- | --- | --- | --- | --- |
| [x] | 29.1 | Files `/littlefs/games/<id>.lua`, up to 12, up to 128 KiB, header line with JSON metadata | `modules/game_store/include/games/game_store.h:8` | `crates/storage/src/game_store.rs` |
| [x] | 29.2 | Mount without formatting; a damaged file system is reported | `modules/game_store/src/game_store.c:35` | `crates/storage/src/game_store.rs` |
| [x] | 29.3 | Upload into a staging file, rename at the end, old file stays on failure | `modules/game_store/src/game_store.c:233` | `crates/storage/src/game_store.rs` |
| [x] | 29.4 | Catalogue sorted by title | `src/screens/game_screen.cpp:495` | `crates/screens/src/screens/game_screen.rs` |
| [x] | 29.5 | Lua VM limits: 256 KiB, 200000 instructions, 20 ms per call, 250 ms for init | `src/screens/game_screen.cpp:32` | `crates/screens/src/screens/game_screen.rs` |
| [x] | 29.6 | Blocked globals, only base, math, table, string without dump | `src/screens/game_screen.cpp:377` | `crates/screens/src/screens/game_screen.rs` |
| [x] | 29.7 | API: rect, text, tone, haptic, save_score, repeat_input, random, sequence, screen, texture, sprite, column, exit | `src/screens/game_screen.cpp:392` | `crates/screens/src/screens/game_screen.rs` |
| [x] | 29.8 | Limits: 512 draw commands, 96-byte texts, 16 textures and 256 KiB of pixels, 128 notes, 16 labels | `src/screens/game_screen.cpp:33` | `crates/screens/src/screens/game_screen.rs` |
| [x] | 29.9 | Textures: base64 and zlib RGBA | `src/screens/game_screen.cpp:187` | `crates/screens/src/screens/game_screen.rs` |
| [x] | 29.10 | Callbacks init, update(dt, x, y, stick), event(kind, x, y), draw; false means no redraw | `src/screens/game_screen.cpp:624` | `crates/screens/src/screens/game_screen.rs` |
| [x] | 29.11 | Tick every 33 ms; steps over 250 ms count as 33 | `src/slint/ui/game.slint:28` | Shared |
| [x] | 29.12 | Only changed rows are sent to the UI | `src/screens/game_screen.cpp:433` | `crates/screens/src/screens/game_screen.rs` |
| [x] | 29.13 | Error text "Game stopped (callback): ..." | `src/screens/game_screen.cpp:416` | `crates/screens/src/screens/game_screen.rs` |
| [x] | 29.14 | Exit by click then hold, or the Exit button; score saved once | `src/screens/game_screen.cpp:620` | `crates/screens/src/screens/game_screen.rs` |
| [x] | 29.15 | Sounds respect the startup sound setting off | `src/screens/game_screen.cpp:139` | `crates/screens/src/screens/game_screen.rs` |
| [x] | 29.16 | Bundled games flappy, tetris, whack | `fs/games/tetris.lua:1` | `crates/lua/src/lib.rs`. Shared `fs/games`, played in the tests |

## 30. Crash handling

| Done | ID | Feature | C++ | Rust location / status |
| --- | --- | --- | --- | --- |
| [x] | 30.1 | Panic prints a backtrace on the console and restarts at once | `sdkconfig.pingumote_esp32s3_touch_amoled_132:2155` | `crates/hal/src/esp/panic.rs` |
| [x] | 30.2 | Core dump (ELF, with DRAM) to the coredump partition, checked at boot | `sdkconfig.pingumote_esp32s3_touch_amoled_132:2511` | `crates/hal/src/esp/coredump.rs`, `crates/hal/src/coredump_format.rs`. Differs, documented in `docs/CHOICES.md`: stacks and registers only, no DRAM |
| [x] | 30.3 | Task watchdog 5 s with panic, both idle tasks watched | `sdkconfig.pingumote_esp32s3_touch_amoled_132:2181` | `crates/hal/src/esp/wdt.rs` |
| [x] | 30.4 | Interrupt watchdog 300 ms on both cores | `sdkconfig.pingumote_esp32s3_touch_amoled_132:2176` | `crates/hal/src/esp/wdt.rs`. Differs, documented in `docs/CHOICES.md`: the first 300 ms give a warning, the second a restart |
| [x] | 30.5 | Brownout detector level 7 | `sdkconfig.pingumote_esp32s3_touch_amoled_132:1899` | `crates/hal/src/esp/boot.rs`. A reset without the interrupt that prints a line |
| [x] | 30.6 | Bootloader watchdog 9 s | `sdkconfig.pingumote_esp32s3_touch_amoled_132:739` | `crates/hal/src/esp/boot.rs`, `crates/hal/src/esp/wdt.rs`. The RTC watchdog also covers the start of PSRAM and the code copy |
| [x] | 30.7 | No app rollback: a new image is valid once it is selected | `sdkconfig.pingumote_esp32s3_touch_amoled_132:678` | `crates/storage/src/ota.rs`. `firmware/tools/build_bootloader.py` |

## 31. Test mode and tools

| Done | ID | Feature | C++ | Rust location / status |
| --- | --- | --- | --- | --- |
| [x] | 31.1 | TEST_MODE: fake ride data every 15 ms after 5 s | `src/remote/test_mode.c:71` | `crates/control/src/test_mode.rs`, `crates/app/src/tasks.rs`. Read against C++, no test |
| [x] | 31.2 | Simulator: run, build, test, web-build, web-serve, panel sizes | `scripts/simulator.py:21` | `firmware/simulator/simulator.py`. The browser version stays UI-only |
| [x] | 31.3 | Simulator: control window, service doubles, scripted fixtures, snapshots | `simulator/main.rs:1016` | `firmware/simulator`: the real firmware with simulated chips and board |
| [x] | 31.4 | Visual report against a base revision | `scripts/simulator_visuals.py:116` | Shared, and `firmware/tests/tools/compare_ui.py` |
| [x] | 31.5 | PR and release previews | `.github/workflows/simulator-publish.yml:1` | Shared, unchanged |
| [x] | 31.6 | Game install and image builder over USB | `scripts/install_game.py:49` | `crates/services/src/game_store.rs`. Shared script. The tests send its commands to the console |
| [x] | 31.7 | Font plan per panel size | `scripts/slint_fonts.py:4` | `crates/ui/build.rs`. Compared with the Python plan in `firmware/tests/tools/test_fonts.py` |
| [x] | 31.8 | Module boundary check | `scripts/check_firmware_boundaries.py:16` | `firmware/tests/tools/check_boundaries.py` |
| [x] | 31.9 | Release discovery API, web tool and VESC script are outside the firmware and stay unchanged | `docs/ota.md:1` | Unchanged |

## 32. Every named constant

Collected by script from the first-party sources. SH8601 command names and bit masks are left out.

| Done | ID | Feature | C++ | Rust location / status |
| --- | --- | --- | --- | --- |
| [x] | 32.1 | `BAT_ADC_F` = `3` | `src/charge/adc/charge_driver_adc.c:12` | `crates/services/src/charge/adc.rs` |
| [x] | 32.2 | `NUM_SAMPLES` = `3` | `src/charge/adc/charge_driver_adc.c:20` | `crates/services/src/charge/adc.rs` |
| [x] | 32.3 | `BAT_ADC` = `-1` | `src/charge/adc/charge_driver_adc.h:11` | `crates/board/build.rs` |
| [x] | 32.4 | `BAT_ADC_F` = `0` | `src/charge/adc/charge_driver_adc.h:14` | `crates/board/build.rs` |
| [x] | 32.5 | `AXP2101_ADDR` = `0x34` | `src/charge/axp2101/charge_driver_axp2101.cpp:18` | `crates/drivers/src/axp2101.rs` |
| [x] | 32.6 | `AXP2101_DEBUG` = `1` | `src/charge/axp2101/charge_driver_axp2101.cpp:19` | `crates/drivers/src/axp2101.rs`. Debug switch of a C driver, not needed |
| [x] | 32.7 | `PMU_INIT_ATTEMPTS` = `3` | `src/charge/charge_driver.c:21` | `crates/services/src/charge/charge_driver.rs` |
| [x] | 32.8 | `PMU_INIT_RETRY_DELAY_MS` = `10` | `src/charge/charge_driver.c:22` | `crates/services/src/charge/charge_driver.rs` |
| [x] | 32.9 | `SY6970_ADDR` = `0x6A` | `src/charge/sy6970/charge_driver_sy6970.cpp:21` | `crates/drivers/src/sy6970.rs` |
| [x] | 32.10 | `SY6970_DEBUG` = `0` | `src/charge/sy6970/charge_driver_sy6970.cpp:22` | `crates/drivers/src/sy6970.rs`. Debug switch of a C driver, not needed |
| [x] | 32.11 | `SY6970_DPDM_DETECT` = `1` | `src/charge/sy6970/charge_driver_sy6970.cpp:27` | `crates/board/build.rs` |
| [x] | 32.12 | `SY6970_IR_COMP_MOHM` = `80` | `src/charge/sy6970/charge_driver_sy6970.cpp:33` | `crates/board/build.rs` |
| [x] | 32.13 | `SY6970_IR_COMP_CLAMP_MV` = `128` | `src/charge/sy6970/charge_driver_sy6970.cpp:36` | `crates/board/build.rs` |
| [x] | 32.14 | `power` = `PPM.readRegister(0x0B)` | `src/charge/sy6970/charge_driver_sy6970.cpp:109` | `crates/drivers/src/sy6970.rs` |
| [x] | 32.15 | `config` = `PPM.readRegister(0x09)` | `src/charge/sy6970/charge_driver_sy6970.cpp:110` | `crates/drivers/src/sy6970.rs` |
| [x] | 32.16 | `charge_current` = `status == PowersSY6970::CHARGE_STATE_NO_CHARGE ? 0 : PPM.readRegister(0x12)` | `src/charge/sy6970/charge_driver_sy6970.cpp:258` | `crates/drivers/src/sy6970.rs`. A local variable in C++ |
| [x] | 32.17 | `power_status` = `PPM.readRegister(0x0B)` | `src/charge/sy6970/charge_driver_sy6970.cpp:281` | `crates/drivers/src/sy6970.rs`. A local variable in C++ |
| [x] | 32.18 | `reg00` = `i2c_read(SY6970_ADDR, 0x00, &input, 1, 100) == ESP_OK ? input : -1` | `src/charge/sy6970/charge_driver_sy6970.cpp:289` | `crates/drivers/src/sy6970.rs`. A local variable in C++ |
| [x] | 32.19 | `reg03` = `i2c_read(SY6970_ADDR, 0x03, &config, 1, 100) == ESP_OK ? config : -1` | `src/charge/sy6970/charge_driver_sy6970.cpp:290` | `crates/drivers/src/sy6970.rs`. A local variable in C++ |
| [x] | 32.20 | `reg13` = `i2c_read(SY6970_ADDR, 0x13, &limits, 1, 100) == ESP_OK ? limits : -1` | `src/charge/sy6970/charge_driver_sy6970.cpp:291` | `crates/drivers/src/sy6970.rs`. A local variable in C++ |
| [x] | 32.21 | `fault_latched` = `PPM.readRegister(0x0C)` | `src/charge/sy6970/charge_driver_sy6970.cpp:298` | `crates/drivers/src/sy6970.rs`. A local variable in C++ |
| [x] | 32.22 | `fault_current` = `PPM.readRegister(0x0C)` | `src/charge/sy6970/charge_driver_sy6970.cpp:299` | `crates/drivers/src/sy6970.rs`. A local variable in C++ |
| [x] | 32.23 | `sampled_at` = `(uint32_t)(esp_timer_get_time() / 1000)` | `src/charge/sy6970/charge_driver_sy6970.cpp:300` | `crates/drivers/src/sy6970.rs`. A local variable in C++ |
| [x] | 32.24 | `LCD_PIXEL_CLOCK_HZ` = `(20 * 1000 * 1000)` | `src/display/gc9a01/display_driver_gc9a01.h:10` | `crates/drivers/src/gc9a01.rs`. Not used in C++ |
| [x] | 32.25 | `SW_ROTATE` = `1` | `src/display/panel.cpp:25` | `crates/drivers/src/panel.rs`. Not used in C++ |
| [x] | 32.26 | `LCD_HOST` = `SPI2_HOST` | `src/display/panel.cpp:34` | `crates/hal/src/esp/lcd.rs` |
| [x] | 32.27 | `LCD_CMD_BITS` = `8` | `src/display/panel.cpp:35` | `crates/hal/src/esp/lcd.rs` |
| [x] | 32.28 | `LCD_PARAM_BITS` = `8` | `src/display/panel.cpp:36` | `crates/hal/src/esp/lcd.rs` |
| [x] | 32.29 | `LCD_OPCODE_WRITE_CMD` = `(0x02ULL)` | `src/display/sh8601/display_driver_sh8601.c:15` | `crates/hal/src/esp/lcd.rs` |
| [x] | 32.30 | `LCD_OPCODE_READ_CMD` = `(0x03ULL)` | `src/display/sh8601/display_driver_sh8601.c:16` | `crates/hal/src/esp/lcd.rs` |
| [x] | 32.31 | `LCD_OPCODE_WRITE_COLOR` = `(0x32ULL)` | `src/display/sh8601/display_driver_sh8601.c:17` | `crates/hal/src/esp/lcd.rs` |
| [x] | 32.32 | `USE_QSPI_INTERFACE` = `1` | `src/display/sh8601/display_driver_sh8601.c:18` | `crates/drivers/src/sh8601.rs`. Not used in C++ |
| [x] | 32.33 | `LCD_PIXEL_CLOCK_HZ` = `(80 * 1000 * 1000)` | `src/display/sh8601/display_driver_sh8601.h:12` | `crates/drivers/src/panel.rs` |
| [x] | 32.34 | `SH8601_MAXWIDTH` = `480` | `src/display/sh8601/display_driver_sh8601.h:14` | `crates/drivers/src/sh8601.rs`. Not used in C++ |
| [x] | 32.35 | `SH8601_MAXHEIGHT` = `480` | `src/display/sh8601/display_driver_sh8601.h:15` | `crates/drivers/src/sh8601.rs`. Not used in C++ |
| [x] | 32.36 | `SH8601_SLPIN_DELAY` = `120` | `src/display/sh8601/display_driver_sh8601.h:18` | `crates/drivers/src/sh8601.rs`. Not used in C++ |
| [x] | 32.37 | `SH8601_SLPOUT_DELAY` = `120` | `src/display/sh8601/display_driver_sh8601.h:19` | `crates/drivers/src/sh8601.rs` |
| [x] | 32.38 | `SH8601_HBMCTL_OFF` = `0x10` | `src/display/sh8601/display_driver_sh8601.h:81` | `crates/drivers/src/sh8601.rs` |
| [x] | 32.39 | `SH8601_HBMCTL_ON` = `0x12` | `src/display/sh8601/display_driver_sh8601.h:82` | `crates/drivers/src/sh8601.rs` |
| [x] | 32.40 | `SH8601_MADCTL_X_AXIS_FLIP` = `0x02` | `src/display/sh8601/display_driver_sh8601.h:115` | `crates/drivers/src/sh8601.rs`. Not used in C++ |
| [x] | 32.41 | `SH8601_MADCTL_Y_AXIS_FLIP` = `0x05` | `src/display/sh8601/display_driver_sh8601.h:116` | `crates/drivers/src/sh8601.rs`. Not used in C++ |
| [x] | 32.42 | `SH8601_MADCTL_RGB` = `0x00` | `src/display/sh8601/display_driver_sh8601.h:119` | `crates/drivers/src/sh8601.rs`. Not used in C++ |
| [x] | 32.43 | `SH8601_MADCTL_BGR` = `0x08` | `src/display/sh8601/display_driver_sh8601.h:120` | `crates/drivers/src/sh8601.rs`. Not used in C++ |
| [x] | 32.44 | `SH8601_MADCTL_COLOR_ORDER` = `SH8601_MADCTL_RGB` | `src/display/sh8601/display_driver_sh8601.h:121` | `crates/drivers/src/sh8601.rs`. Not used in C++ |
| [x] | 32.45 | `DRV2605_ADDR` = `0x5A` | `src/haptic/drv2605/haptic_driver_drv2605.cpp:12` | `crates/drivers/src/drv2605.rs` |
| [x] | 32.46 | `LRA_RATED_VOLTAGE` = `1.2f` | `src/haptic/drv2605/haptic_driver_drv2605.cpp:15` | `crates/drivers/src/drv2605.rs`. Not used in C++ |
| [x] | 32.47 | `LRA_OVERDRIVE_VOLTAGE` = `2.4f` | `src/haptic/drv2605/haptic_driver_drv2605.cpp:16` | `crates/drivers/src/drv2605.rs`. Not used in C++ |
| [x] | 32.48 | `LRA_FREQUENCY` = `170.0f` | `src/haptic/drv2605/haptic_driver_drv2605.cpp:17` | `crates/drivers/src/drv2605.rs`. Not used in C++ |
| [x] | 32.49 | `LRA_IMPEDANCE` = `9.0f` | `src/haptic/drv2605/haptic_driver_drv2605.cpp:18` | `crates/drivers/src/drv2605.rs`. Not used in C++ |
| [x] | 32.50 | `DRV2605_BEGIN_ATTEMPTS` = `3` | `src/haptic/drv2605/haptic_driver_drv2605.cpp:23` | `crates/drivers/src/drv2605.rs` |
| [x] | 32.51 | `DRV2606_MAX_INIT_WAIT_MS` = `300` | `src/haptic/drv2605/haptic_driver_drv2605.cpp:197` | `crates/drivers/src/drv2605.rs` |
| [x] | 32.52 | `DRV2605_INIT_POLL_INTERVAL_MS` = `20` | `src/haptic/drv2605/haptic_driver_drv2605.cpp:198` | `crates/drivers/src/drv2605.rs` |
| [x] | 32.53 | `BRIGHTNESS_SWITCH_DEBOUNCE_MS` = `500` | `src/imu/brightness_switch.c:3` | `crates/core/src/imu/brightness_switch.rs` |
| [x] | 32.54 | `alpha` = `dt / (300.0f + dt)` | `src/imu/movement_detector.c:27` | `crates/core/src/imu/movement_detector.rs` |
| [x] | 32.55 | `FILTER_MS` = `150.0f` | `src/imu/raise_detector.c:6` | `crates/core/src/imu/raise_detector.rs` |
| [x] | 32.56 | `ENTER_Z` = `0.75f` | `src/imu/raise_detector.c:7` | `crates/core/src/imu/raise_detector.rs` |
| [x] | 32.57 | `EXIT_Z` = `0.55f` | `src/imu/raise_detector.c:8` | `crates/core/src/imu/raise_detector.rs` |
| [x] | 32.58 | `PICKUP_RESIDUAL_G` = `0.12f` | `src/imu/raise_detector.c:9` | `crates/core/src/imu/raise_detector.rs` |
| [x] | 32.59 | `MIN_ACCEL_G` = `0.8f` | `src/imu/raise_detector.c:10` | `crates/core/src/imu/raise_detector.rs` |
| [x] | 32.60 | `MAX_ACCEL_G` = `1.2f` | `src/imu/raise_detector.c:11` | `crates/core/src/imu/raise_detector.rs` |
| [x] | 32.61 | `MAX_RAISED_MS` = `15000` | `src/imu/raise_detector.c:12` | `crates/core/src/imu/raise_detector.rs` |
| [x] | 32.62 | `ARM_MS` = `2500` | `src/imu/raise_detector.c:13` | `crates/core/src/imu/raise_detector.rs` |
| [x] | 32.63 | `SAMPLE_GAP_MS` = `250` | `src/imu/raise_detector.c:14` | `crates/core/src/imu/raise_detector.rs` |
| [x] | 32.64 | `INVALID_MS` = `500` | `src/imu/raise_detector.c:15` | `crates/core/src/imu/raise_detector.rs` |
| [x] | 32.65 | `STICK_ADC_BITWIDTH` = `ADC_BITWIDTH_12` | `src/remote/adc.h:11` | `crates/control/src/adc.rs` |
| [x] | 32.66 | `STICK_MAX_VAL` = `((1 << STICK_ADC_BITWIDTH) - 1)` | `src/remote/adc.h:12` | `crates/core/src/stick/mod.rs` |
| [x] | 32.67 | `STICK_MID_VAL` = `((STICK_MAX_VAL / 2) - 1)` | `src/remote/adc.h:13` | `crates/core/src/stick/mod.rs` |
| [x] | 32.68 | `STICK_MIN_VAL` = `0` | `src/remote/adc.h:14` | `crates/core/src/stick/mod.rs` |
| [x] | 32.69 | `STICK_DEADBAND` = `10` | `src/remote/adc.h:15` | `crates/core/src/stick/mod.rs` |
| [x] | 32.70 | `STICK_DEADBAND_MAX` = `(STICK_MAX_VAL / 8)` | `src/remote/adc.h:16` | `crates/core/src/stick/mod.rs` |
| [x] | 32.71 | `STICK_EXPO` = `1` | `src/remote/adc.h:17` | `crates/core/src/stick/mod.rs` |
| [x] | 32.72 | `INVERT_Y_AXIS` = `0` | `src/remote/adc.h:21` | `crates/control/src/adc.rs` |
| [x] | 32.73 | `INVERT_X_AXIS` = `0` | `src/remote/adc.h:24` | `crates/control/src/adc.rs` |
| [x] | 32.74 | `BUZZER_DELAY_MS` = `50` | `src/remote/buzzer.c:25` | `crates/core/src/buzzer.rs` |
| [x] | 32.75 | `BUZZER_CHANNEL` = `LEDC_CHANNEL_1` | `src/remote/buzzer.c:26` | `crates/services/src/buzzer.rs` |
| [x] | 32.76 | `BUZZER_TIMER` = `LEDC_TIMER_1` | `src/remote/buzzer.c:27` | `crates/services/src/buzzer.rs` |
| [x] | 32.77 | `BUZZER_RESOLUTION` = `LEDC_TIMER_10_BIT` | `src/remote/buzzer.c:28` | `crates/services/src/buzzer.rs` |
| [x] | 32.78 | `BUZZER_MAX_DUTY` = `((1 << 10) - 1)` | `src/remote/buzzer.c:29` | `crates/services/src/buzzer.rs` |
| [x] | 32.79 | `melody_duration` = `900` | `src/remote/buzzer.c:42` | `crates/core/src/buzzer.rs` |
| [x] | 32.80 | `SEQUENCE_TICK_MS` = `10` | `src/remote/buzzer.c:45` | `crates/core/src/buzzer.rs` |
| [x] | 32.81 | `NOTE_GAP_MS` = `18` | `src/remote/buzzer.c:46` | `crates/core/src/buzzer.rs` |
| [x] | 32.82 | `CONNECTION_TIMER_DELAY_MS` = `20` | `src/remote/connection.c:25` | `crates/core/src/control/connection.rs` |
| [x] | 32.83 | `RECONNECTING_DURATION_MS` = `1000` | `src/remote/connection.c:26` | `crates/core/src/control/connection.rs` |
| [x] | 32.84 | `TIMEOUT_DURATION_MS` = `30000` | `src/remote/connection.c:27` | `crates/core/src/control/connection.rs` |
| [x] | 32.85 | `largest` = `heap_caps_get_largest_free_block(MALLOC_CAP_INTERNAL \| MALLOC_CAP_8BIT)` | `src/remote/console.c:389` | `crates/services/src/console.rs`. Not needed |
| [x] | 32.86 | `I2C_MASTER_NUM` = `I2C_NUM_0` | `src/remote/i2c.c:12` | `crates/services/src/i2c.rs` |
| [x] | 32.87 | `DEBUG_IMU` = `0` | `src/remote/imu.c:23` | `crates/services/src/imu.rs` |
| [x] | 32.88 | `MAX_IMU_CALLBACKS` = `4` | `src/remote/imu.c:27` | `crates/services/src/imu.rs` |
| [x] | 32.89 | `STICK_ENGAGE` = `0.45f` | `src/remote/input_router.c:7` | `crates/control/src/input_router.rs` |
| [x] | 32.90 | `STICK_RELEASE` = `0.2f` | `src/remote/input_router.c:8` | `crates/control/src/input_router.rs` |
| [x] | 32.91 | `INPUT_ONCE` = `input_repeat(0, 0)` | `src/remote/input_router.h:40` | `crates/control/src/input_router.rs` |
| [x] | 32.92 | `LEDC_CHANNEL` = `LEDC_CHANNEL_2` | `src/remote/led.c:30` | `crates/services/src/led.rs`. Not used in C++ |
| [x] | 32.93 | `LEDC_TIMER` = `LEDC_TIMER_2` | `src/remote/led.c:31` | `crates/services/src/led.rs`. Not used in C++ |
| [x] | 32.94 | `LED_STRIP_RMT_RES_HZ` = `(10 * 1000 * 1000)` | `src/remote/led.c:32` | `crates/hal/src/led_pulses.rs` |
| [x] | 32.95 | `ANIMATION_DELAY_MS` = `10` | `src/remote/led.c:40` | `crates/core/src/led.rs` |
| [x] | 32.96 | `BRIGHTNESS_STEP` = `5` | `src/remote/led.c:41` | `crates/core/src/led.rs` |
| [x] | 32.97 | `TRANSITION_DURATION_US` = `200000` | `src/remote/led.c:42` | `crates/core/src/led.rs` |
| [x] | 32.98 | `ORCHESTRATOR_PERIOD_MS` = `250` | `src/remote/orchestrator.c:9` | `crates/services/src/console.rs` |
| [x] | 32.99 | `MEM_REPORT_EVERY` = `8` | `src/remote/orchestrator.c:10` | `crates/services/src/console.rs` |
| [x] | 32.100 | `INT_SETTLE_TIME_MS` = `200` | `src/remote/powermanagement.c:40` | `crates/services/src/powermanagement.rs` |
| [x] | 32.101 | `ERROR_NOTE_DURATION` = `500` | `src/remote/powermanagement.c:41` | `crates/services/src/powermanagement.rs` |
| [x] | 32.102 | `PMU_INT_NOTE_DURATION` = `100` | `src/remote/powermanagement.c:44` | `crates/services/src/powermanagement.rs` |
| [x] | 32.103 | `SHIPPING_ERROR_MARKER` = `0x53484950` | `src/remote/powermanagement.c:65` | `crates/services/src/powermanagement.rs` |
| [x] | 32.104 | `btn_pin` = `(gpio_num_t)pins.btn1_gpio` | `src/remote/powermanagement.c:134` | `crates/services/src/powermanagement.rs`. A local variable in C++ |
| [x] | 32.105 | `POWER_LEDC_CHANNEL` = `LEDC_CHANNEL_3` | `src/remote/powermanagement.c:242` | `crates/services/src/powermanagement.rs` |
| [x] | 32.106 | `POWER_LEDC_TIMER` = `LEDC_TIMER_3` | `src/remote/powermanagement.c:243` | `crates/services/src/powermanagement.rs` |
| [x] | 32.107 | `POWER_TIMER` = `LEDC_TIMER_3` | `src/remote/powermanagement.c:244` | `crates/services/src/powermanagement.rs` |
| [x] | 32.108 | `POWER_RESOLUTION` = `LEDC_TIMER_8_BIT` | `src/remote/powermanagement.c:245` | `crates/services/src/powermanagement.rs` |
| [x] | 32.109 | `POWER_MAX_DUTY` = `(1 << 8)` | `src/remote/powermanagement.c:247` | `crates/services/src/powermanagement.rs` |
| [x] | 32.110 | `wake_pins` = `esp_sleep_get_ext1_wakeup_status()` | `src/remote/powermanagement.c:398` | `crates/services/src/powermanagement.rs`. A local variable in C++ |
| [x] | 32.111 | `ext1` = `(causes & BIT(ESP_SLEEP_WAKEUP_EXT1)) != 0` | `src/remote/powermanagement.c:399` | `crates/services/src/powermanagement.rs`. A local variable in C++ |
| [x] | 32.112 | `button_wake` = `ext1 && input_pins_button_enabled() && (wake_pins & BIT64(pins.btn1_gpio))` | `src/remote/powermanagement.c:400` | `crates/services/src/powermanagement.rs`. A local variable in C++ |
| [x] | 32.113 | `POWER_MANAGEMENT_MAX_DELAY` = `1000 * 1000` | `src/remote/powermanagement.c:495` | `crates/services/src/powermanagement.rs` |
| [x] | 32.114 | `FORCE_SLEEP_HOLD_US` = `(10 * 1000 * 1000)` | `src/remote/powermanagement.c:498` | `crates/services/src/powermanagement.rs` |
| [x] | 32.115 | `ext1_wake` = `(wakeup_causes & BIT(ESP_SLEEP_WAKEUP_EXT1)) != 0` | `src/remote/powermanagement.c:629` | `crates/services/src/powermanagement.rs`. A local variable in C++ |
| [x] | 32.116 | `RX_QUEUE_SIZE` = `10` | `src/remote/receiver.c:28` | `crates/control/src/receiver.rs` |
| [x] | 32.117 | `CHANNEL_HOP_INTERVAL_MS` = `200` | `src/remote/receiver.c:185` | `crates/core/src/control/receiver.rs` |
| [x] | 32.118 | `RECEIVER_TASK_DELAY_MS` = `5` | `src/remote/receiver.c:186` | `crates/core/src/control/receiver.rs` |
| [x] | 32.119 | `RECONNECT_HOP_GRACE_MS` = `3000` | `src/remote/receiver.c:190` | `crates/core/src/control/receiver.rs` |
| [x] | 32.120 | `NUM_AVAIL_WIFI_CHANNELS` = `14` | `src/remote/receiver.c:191` | `crates/core/src/control/receiver.rs` |
| [x] | 32.121 | `RSSI_NONE` = `-100` | `src/remote/receiver.h:13` | `crates/control/src/receiver.rs` |
| [x] | 32.122 | `RSSI_POOR` = `-95` | `src/remote/receiver.h:14` | `crates/control/src/receiver.rs` |
| [x] | 32.123 | `RSSI_FAIR` = `-85` | `src/remote/receiver.h:15` | `crates/control/src/receiver.rs` |
| [x] | 32.124 | `RSSI_GOOD` = `-75` | `src/remote/receiver.h:16` | `crates/control/src/receiver.rs` |
| [x] | 32.125 | `DOUBLE_HOLD_MS` = `400` | `src/remote/remoteinputs.c:318` | `crates/control/src/remoteinputs.rs` |
| [x] | 32.126 | `btn_pin` = `(gpio_num_t)btn1_gpio_cfg.gpio_num` | `src/remote/remoteinputs.c:441` | `crates/control/src/remoteinputs.rs`. A local variable in C++ |
| [x] | 32.127 | `BL_LEVEL_DEFAULT` = `200` | `src/remote/settings.c:38` | `crates/settings/src/records.rs` |
| [x] | 32.128 | `DEFAULT_AUTO_OFF_TIME` = `AUTO_OFF_5_MINUTES` | `src/remote/settings.c:42` | `crates/settings/src/records.rs` |
| [x] | 32.129 | `COMMAND_TIMEOUT` = `1000` | `src/remote/transmitter.c:26` | `crates/control/src/transmitter.rs`. Not used in C++ |
| [x] | 32.130 | `BLE_MIN_SEND_INTERVAL_MS` = `20` | `src/remote/transmitter.c:31` | `crates/core/src/control/transmitter.rs` |
| [x] | 32.131 | `BLE_POKE_INTERVAL_MS` = `100` | `src/remote/transmitter.c:32` | `crates/core/src/control/transmitter.rs` |
| [x] | 32.132 | `BLE_BACKOFF_MS` = `100` | `src/remote/transmitter.c:33` | `crates/core/src/control/transmitter.rs` |
| [x] | 32.133 | `TX_ERROR_LOG_INTERVAL_MS` = `1000` | `src/remote/transmitter.c:35` | `crates/core/src/control/transmitter.rs` |
| [x] | 32.134 | `MAX_UPDATE_DELAY_MS` = `500` | `src/remote/transmitter.c:60` | `crates/core/src/control/transmitter.rs` |
| [x] | 32.135 | `FIRMWARE_ID` = `"PUBREMOTE-0_0_1"` | `src/remote/transmitter.h:12` | `crates/core/src/control/transmitter.rs`. Not used in C++ |
| [x] | 32.136 | `VEHICLE_STATE_LOOP_TIME_MS` = `100` | `src/remote/vehicle_state.c:12` | `crates/services/src/vehicle_state.rs` |
| [x] | 32.137 | `VEHICLE_STATE_DEBUG` = `0` | `src/remote/vehicle_state.c:13` | `crates/services/src/vehicle_state.rs`. Not used in C++ |
| [x] | 32.138 | `SAMPLE_PERIOD_US` = `10000` | `src/remote/wake_button_sampler.c:24` | `crates/services/src/wake_button_sampler.rs` |
| [x] | 32.139 | `SAMPLE_COUNT` = `(POWER_ON_HOLD_MS / 10)` | `src/remote/wake_button_sampler.c:25` | `crates/services/src/wake_button_sampler.rs` |
| [x] | 32.140 | `SAMPLE_RESULT_WORD` = `126` | `src/remote/wake_button_sampler.c:26` | `crates/services/src/wake_button_sampler.rs` |
| [x] | 32.141 | `SAMPLE_COUNT_WORD` = `127` | `src/remote/wake_button_sampler.c:27` | `crates/services/src/wake_button_sampler.rs` |
| [x] | 32.142 | `SAMPLER_MAGIC` = `0x57414b45U` | `src/remote/wake_button_sampler.c:28` | `crates/hal/src/wake_sampler.rs` |
| [x] | 32.143 | `SAMPLER_MEM` = `((volatile uint32_t *)RTC_SLOW_MEM)` | `src/remote/wake_button_sampler.c:29` | `crates/hal/src/esp/ulp.rs` |
| [x] | 32.144 | `ESP_MAXIMUM_RETRY` = `5` | `src/remote/wifi.c:7` | `crates/core/src/wifi.rs` |
| [x] | 32.145 | `RECONNECT_DELAY_MS` = `5000` | `src/remote/wifi.c:8` | `crates/core/src/wifi.rs` |
| [x] | 32.146 | `WIFI_SCAN_MAX_RECORDS` = `40` | `src/remote/wifi.c:9` | `crates/core/src/wifi.rs` |
| [x] | 32.147 | `check_interval_ms` = `200` | `src/remote/wifi.c:485` | `crates/core/src/wifi.rs` |
| [x] | 32.148 | `max_wait_ms` = `30000` | `src/remote/wifi.c:486` | `crates/core/src/wifi.rs` |
| [x] | 32.149 | `WIFI_CONNECTED_BIT` = `BIT0` | `src/remote/wifi.h:22` | `crates/net/src/wifi.rs` |
| [x] | 32.150 | `WIFI_FAIL_BIT` = `BIT1` | `src/remote/wifi.h:23` | `crates/net/src/wifi.rs` |
| [x] | 32.151 | `input` = `status.registers[0x00]` | `src/screens/about_screen.cpp:53` | `crates/screens/src/screens/about_screen.rs` |
| [x] | 32.152 | `config` = `status.registers[0x03]` | `src/screens/about_screen.cpp:54` | `crates/screens/src/screens/about_screen.rs` |
| [x] | 32.153 | `power` = `status.registers[0x0B]` | `src/screens/about_screen.cpp:55` | `crates/screens/src/screens/about_screen.rs` |
| [x] | 32.154 | `limits` = `status.registers[0x13]` | `src/screens/about_screen.cpp:56` | `crates/screens/src/screens/about_screen.rs` |
| [x] | 32.155 | `charger_start` = `memory_start + 5` | `src/screens/about_screen.cpp:188` | `crates/screens/src/screens/about_screen.rs` |
| [x] | 32.156 | `minutes` = `((seconds + 299) / 300) * 5` | `src/screens/charge_screen.cpp:146` | `crates/screens/src/screens/charge_screen.rs` |
| [x] | 32.157 | `LUA_BUDGET` = `256 * 1024` | `src/screens/game_screen.cpp:32` | `crates/screens/src/screens/game_screen.rs` |
| [x] | 32.158 | `MAX_COMMANDS` = `512` | `src/screens/game_screen.cpp:33` | `crates/screens/src/screens/game_api.rs` |
| [x] | 32.159 | `CALIBRATION_STEP_START` = `0` | `src/screens/input_calibration_screen.cpp:21` | `crates/screens/src/screens/input_calibration_screen.rs` |
| [x] | 32.160 | `CALIBRATION_STEP_CENTER` = `1` | `src/screens/input_calibration_screen.cpp:22` | `crates/screens/src/screens/input_calibration_screen.rs` |
| [x] | 32.161 | `CALIBRATION_STEP_MINMAX` = `2` | `src/screens/input_calibration_screen.cpp:23` | `crates/screens/src/screens/input_calibration_screen.rs` |
| [x] | 32.162 | `CALIBRATION_STEP_DEADBAND` = `3` | `src/screens/input_calibration_screen.cpp:24` | `crates/screens/src/screens/input_calibration_screen.rs` |
| [x] | 32.163 | `CALIBRATION_STEP_EXPO` = `4` | `src/screens/input_calibration_screen.cpp:25` | `crates/screens/src/screens/input_calibration_screen.rs` |
| [x] | 32.164 | `CALIBRATION_STEP_STICK_FLAGS` = `5` | `src/screens/input_calibration_screen.cpp:26` | `crates/screens/src/screens/input_calibration_screen.rs` |
| [x] | 32.165 | `CALIBRATION_STEP_DONE` = `6` | `src/screens/input_calibration_screen.cpp:27` | `crates/screens/src/screens/input_calibration_screen.rs` |
| [x] | 32.166 | `ARC_QUANT_STEPS` = `256.0f` | `src/screens/stats_screen.cpp:46` | `crates/screens/src/screens/stats_screen.rs` |
| [x] | 32.167 | `current` = `display_get_hbm() ? 256 : display_get_bl_level()` | `src/screens/stats_screen.cpp:302` | `crates/screens/src/screens/stats_screen.rs` |
| [x] | 32.168 | `requested` = `hbm ? 256 : level` | `src/screens/stats_screen.cpp:303` | `crates/screens/src/screens/stats_screen.rs` |
| [x] | 32.169 | `FORCE_UPDATE` = `0` | `src/screens/update_screen.cpp:27` | 0 in C++, nothing to port |
| [x] | 32.170 | `UPDATE_TASK_STACK_BYTES` = `8192` | `src/screens/update_screen.cpp:29` | `crates/screens/src/screens/update_screen.rs`. 32 KB in PSRAM, C++ has 8 KB of internal RAM |
| [x] | 32.171 | `minimum` = `std::chrono::milliseconds(500)` | `src/utilities/ui_operation.cpp:91` | `crates/screens/src/ui_operation.rs` |
| [x] | 32.172 | `CHARGE_ESTIMATOR_VOLTAGE_BINS` = `26` | `modules/charge_estimator/include/charge/charge_estimator.h:10` | `crates/core/src/charge_estimator.rs` |
| [x] | 32.173 | `CHARGE_ESTIMATOR_CURRENT_BINS` = `10` | `modules/charge_estimator/include/charge/charge_estimator.h:11` | `crates/core/src/charge_estimator.rs` |
| [x] | 32.174 | `CHARGE_ESTIMATOR_VERSION` = `0x43455431u` | `modules/charge_estimator/include/charge/charge_estimator.h:13` | `crates/core/src/charge_estimator.rs` |
| [x] | 32.175 | `MAX_SESSION_SECONDS` = `(12 * 60 * 60)` | `modules/charge_estimator/src/charge_estimator.c:4` | `crates/core/src/charge_estimator.rs` |
| [x] | 32.176 | `MAX_SAMPLE_GAP_MS` = `10000` | `modules/charge_estimator/src/charge_estimator.c:5` | `crates/core/src/charge_estimator.rs` |
| [x] | 32.177 | `SETTLE_MS` = `15000` | `modules/charge_estimator/src/charge_estimator.c:6` | `crates/core/src/charge_estimator.rs` |
| [x] | 32.178 | `HISTORY_SESSIONS` = `4` | `modules/charge_estimator/src/charge_estimator.c:7` | `crates/core/src/charge_estimator.rs` |
| [x] | 32.179 | `MAX_HISTORY_AGE` = `8` | `modules/charge_estimator/src/charge_estimator.c:8` | `crates/core/src/charge_estimator.rs` |
| [x] | 32.180 | `weight` = `relevant(model, cell) ? cell->sessions : 0` | `modules/charge_estimator/src/charge_estimator.c:75` | `crates/core/src/charge_estimator.rs`. A local variable in C++ |
| [x] | 32.181 | `valid_voltage` = `voltage_mv >= 3000 && voltage_mv <= 4350` | `modules/charge_estimator/src/charge_estimator.c:87` | `crates/core/src/charge_estimator.rs` |
| [x] | 32.182 | `duration` = `session->active ? (now_ms - session->started_ms) / 1000 : 0` | `modules/charge_estimator/src/charge_estimator.c:93` | `crates/core/src/charge_estimator.rs`. A local variable in C++ |
| [x] | 32.183 | `voltage_alpha` = `(float)dt / (5000.0f + dt)` | `modules/charge_estimator/src/charge_estimator.c:118` | `crates/core/src/charge_estimator.rs` |
| [x] | 32.184 | `current_alpha` = `(float)dt / (10000.0f + dt)` | `modules/charge_estimator/src/charge_estimator.c:119` | `crates/core/src/charge_estimator.rs` |
| [x] | 32.185 | `COLOR_BACKGROUND` = `0x000000` | `modules/config/include/colors.h:4` | `crates/core/src/control/utilization.rs` |
| [x] | 32.186 | `COLOR_PRIMARY` = `0x2095F6` | `modules/config/include/colors.h:5` | `crates/settings/src/records.rs` |
| [x] | 32.187 | `COLOR_PRIMARY_TEXT` = `0xFFFFFF` | `modules/config/include/colors.h:6` | `crates/core/src/control/utilization.rs` |
| [x] | 32.188 | `COLOR_STRUCTURE` = `0x414141` | `modules/config/include/colors.h:7` | `crates/core/src/control/utilization.rs` |
| [x] | 32.189 | `RSSI_BAR_ON` = `0xFFFFFF` | `modules/config/include/colors.h:9` | `crates/core/src/control/utilization.rs` |
| [x] | 32.190 | `RSSI_BAR_OFF` = `0x717171` | `modules/config/include/colors.h:10` | `crates/core/src/control/utilization.rs` |
| [x] | 32.191 | `COLOR_CAUTION` = `0xFFC145` | `modules/config/include/colors.h:13` | `crates/core/src/control/utilization.rs` |
| [x] | 32.192 | `COLOR_WARNING` = `0xFF8B3E` | `modules/config/include/colors.h:14` | `crates/core/src/control/utilization.rs` |
| [x] | 32.193 | `COLOR_CRITICAL` = `0xFF6369` | `modules/config/include/colors.h:15` | `crates/core/src/control/utilization.rs` |
| [x] | 32.194 | `COLOR_ACTIVE` = `0x676767` | `modules/config/include/colors.h:16` | `crates/core/src/control/utilization.rs` |
| [x] | 32.195 | `LED_COLOR_CAUTION` = `0xFFD000` | `modules/config/include/colors.h:22` | `crates/core/src/control/utilization.rs` |
| [x] | 32.196 | `LED_COLOR_WARNING` = `0xFF5000` | `modules/config/include/colors.h:23` | `crates/core/src/control/utilization.rs` |
| [x] | 32.197 | `LED_COLOR_CRITICAL` = `0xFF0000` | `modules/config/include/colors.h:24` | `crates/core/src/control/utilization.rs` |
| [x] | 32.198 | `COLOR_SUCCESS` = `0x0EAD69` | `modules/config/include/colors.h:25` | `crates/core/src/control/utilization.rs` |
| [x] | 32.199 | `TEST_MODE` = `0` | `modules/config/include/config.h:10` | `crates/board/src/lib.rs` |
| [x] | 32.200 | `DEBUG_MEMORY` = `0` | `modules/config/include/config.h:13` | `crates/board/src/lib.rs` |
| [x] | 32.201 | `POWER_ON_HOLD_MS` = `500` | `modules/config/include/config.h:16` | `crates/board/src/lib.rs` |
| [x] | 32.202 | `MIN_RCV_API_VERSION` = `2` | `modules/config/include/config.h:23` | `crates/board/src/lib.rs` |
| [x] | 32.203 | `TARGET_FPS` = `60` | `modules/config/include/config.h:26` | `crates/board/build.rs` |
| [x] | 32.204 | `MIN_BATTERY_VOLTAGE` = `3000` | `modules/config/include/config.h:29` | `crates/board/src/lib.rs` |
| [x] | 32.205 | `MAX_BATTERY_VOLTAGE` = `4200` | `modules/config/include/config.h:30` | `crates/board/src/lib.rs` |
| [x] | 32.206 | `ACC1_POWER_ON_LEVEL` = `1` | `modules/config/include/config.h:33` | `crates/board/build.rs` |
| [x] | 32.207 | `ACC2_POWER_ON_LEVEL` = `1` | `modules/config/include/config.h:37` | `crates/board/build.rs` |
| [x] | 32.208 | `ACC2_POWER_DEFAULT_LEVEL` = `20` | `modules/config/include/config.h:41` | `crates/board/build.rs` |
| [x] | 32.209 | `I2C_SCL_FREQ_HZ` = `100000` | `modules/config/include/config.h:49` | `crates/board/src/lib.rs` |
| [x] | 32.210 | `JOYSTICK_BUTTON_ENABLED` = `1` | `modules/config/include/config.h:53` | `crates/board/src/lib.rs` |
| [x] | 32.211 | `JOYSTICK_BUTTON_ENABLED` = `0` | `modules/config/include/config.h:55` | `crates/board/src/lib.rs` |
| [x] | 32.212 | `JOYSTICK_X_ENABLED` = `1` | `modules/config/include/config.h:59` | `crates/board/src/lib.rs` |
| [x] | 32.213 | `JOYSTICK_X_ENABLED` = `0` | `modules/config/include/config.h:61` | `crates/board/src/lib.rs` |
| [x] | 32.214 | `JOYSTICK_Y_ENABLED` = `1` | `modules/config/include/config.h:65` | `crates/board/src/lib.rs` |
| [x] | 32.215 | `JOYSTICK_Y_ENABLED` = `0` | `modules/config/include/config.h:67` | `crates/board/src/lib.rs` |
| [x] | 32.216 | `JOYSTICK_BUTTON_LEVEL` = `0` | `modules/config/include/config.h:73` | `crates/board/build.rs` |
| [x] | 32.217 | `TOUCH_ENABLED` = `1` | `modules/config/include/config.h:78` | `crates/board/src/lib.rs` |
| [x] | 32.218 | `TOUCH_ENABLED` = `0` | `modules/config/include/config.h:80` | `crates/board/src/lib.rs` |
| [x] | 32.219 | `TP_RST` = `-1` | `modules/config/include/config.h:84` | `crates/board/build.rs` |
| [x] | 32.220 | `UI_SHAPE` = `(HOR_RES == VER_RES ? 0 : 1)` | `modules/config/include/config.h:89` | `crates/board/build.rs` |
| [x] | 32.221 | `LED_ENABLED` = `1` | `modules/config/include/config.h:94` | `crates/board/src/lib.rs` |
| [x] | 32.222 | `LED_ENABLED` = `0` | `modules/config/include/config.h:96` | `crates/board/src/lib.rs` |
| [x] | 32.223 | `LED_COUNT` = `1` | `modules/config/include/config.h:100` | `crates/board/build.rs` |
| [x] | 32.224 | `BUZZER_ENABLED` = `1` | `modules/config/include/config.h:105` | `crates/board/src/lib.rs` |
| [x] | 32.225 | `BUZZER_ENABLED` = `0` | `modules/config/include/config.h:107` | `crates/board/src/lib.rs` |
| [x] | 32.226 | `BUZZER_LEVEL` = `1` | `modules/config/include/config.h:111` | `crates/board/build.rs` |
| [x] | 32.227 | `HAPTIC_ENABLED` = `1` | `modules/config/include/config.h:116` | `crates/board/src/lib.rs` |
| [x] | 32.228 | `HAPTIC_ENABLED` = `0` | `modules/config/include/config.h:118` | `crates/board/src/lib.rs` |
| [x] | 32.229 | `IMU_ENABLED` = `1` | `modules/config/include/config.h:123` | `crates/board/src/lib.rs` |
| [x] | 32.230 | `IMU_ENABLED` = `0` | `modules/config/include/config.h:125` | `crates/board/src/lib.rs` |
| [x] | 32.231 | `QMI8658_ADDR` = `0x6A` | `modules/config/include/config.h:130` | `crates/board/build.rs` |
| [x] | 32.232 | `IMU_INVERT_X` = `0` | `modules/config/include/config.h:134` | `crates/board/build.rs` |
| [x] | 32.233 | `IMU_INVERT_Y` = `0` | `modules/config/include/config.h:138` | `crates/board/build.rs` |
| [x] | 32.234 | `IMU_INVERT_Z` = `0` | `modules/config/include/config.h:142` | `crates/board/build.rs` |
| [x] | 32.235 | `IMU_SWAP_XY` = `0` | `modules/config/include/config.h:146` | `crates/board/build.rs` |
| [x] | 32.236 | `SETTINGS_VERSION` = `1` | `modules/config/include/remote/settings_types.h:5` | `crates/settings/src/types.rs` |
| [x] | 32.237 | `WIFI_SSID_MAX_BYTES` = `32` | `modules/config/include/remote/settings_types.h:7` | `crates/settings/src/types.rs` |
| [x] | 32.238 | `WIFI_PASSWORD_MAX_BYTES` = `64` | `modules/config/include/remote/settings_types.h:8` | `crates/settings/src/types.rs` |
| [x] | 32.239 | `INPUT_PIN_DISABLED` = `(-1)` | `modules/config/include/remote/settings_types.h:10` | `crates/settings/src/types.rs` |
| [x] | 32.240 | `MAX_PAIRED_DEVICES` = `5` | `modules/config/include/remote/settings_types.h:138` | `crates/settings/src/types.rs` |
| [x] | 32.241 | `PAIRED_MAC_BYTES` = `6` | `modules/config/include/remote/settings_types.h:139` | `crates/settings/src/types.rs` |
| [x] | 32.242 | `DEFAULT_PAIRING_SECRET_CODE` = `UINT32_MAX` | `modules/config/include/remote/settings_types.h:169` | `crates/settings/src/types.rs` |
| [x] | 32.243 | `GAME_MAX_BYTES` = `131072` | `modules/game_store/include/games/game_store.h:8` | `crates/storage/src/game_store.rs` |
| [x] | 32.244 | `GAME_MAX_INSTALLED` = `12` | `modules/game_store/include/games/game_store.h:9` | `crates/storage/src/game_store.rs` |
| [x] | 32.245 | `MANIFEST_CAPACITY` = `2048` | `modules/ota/src/update_client.c:17` | `crates/core/src/update.rs` |
| [x] | 32.246 | `PROTOCOL_BOARD_DATA_BYTES` = `33` | `modules/protocol/include/remote/protocol.h:20` | `crates/core/src/protocol.rs` |
| [x] | 32.247 | `PROTOCOL_INPUT_PACKET_BYTES` = `17` | `modules/protocol/include/remote/protocol.h:21` | `crates/core/src/protocol.rs` |
| [x] | 32.248 | `PROTOCOL_VERSION_PACKET_BYTES` = `8` | `modules/protocol/include/remote/protocol.h:22` | `crates/core/src/protocol.rs` |
| [x] | 32.249 | `PROTOCOL_VERSION_REQUEST_BYTES` = `5` | `modules/protocol/include/remote/protocol.h:23` | `crates/core/src/protocol.rs` |
| [x] | 32.250 | `PROTOCOL_PAIR_RESPONSE_BYTES` = `2` | `modules/protocol/include/remote/protocol.h:24` | `crates/core/src/protocol.rs` |
| [x] | 32.251 | `DIAGNOSTIC_LOG_CAPACITY` = `(16 * 1024)` | `modules/support/include/utilities/diagnostic_log.h:10` | `crates/services/src/diagnostic_log.rs` |
| [x] | 32.252 | `RECORD_CAPACITY` = `384` | `modules/support/src/diagnostic_log.c:13` | `crates/core/src/log_ring.rs` |
| [x] | 32.253 | `MAX_STATS_CALLBACKS` = `16` | `modules/telemetry/src/stats.c:7` | `crates/control/src/stats.rs` |
| [x] | 32.254 | `COMMS_MAC_LEN` = `6` | `modules/transport/include/remote/comms.h:13` | `crates/control/src/comms.rs` |
| [x] | 32.255 | `VESC_COMM_CUSTOM_APP_DATA` = `36` | `modules/transport/include/remote/comms.h:72` | `crates/core/src/transport.rs` |
| [x] | 32.256 | `PUBMOTE_MAGIC` = `169` | `modules/transport/include/remote/comms.h:73` | `crates/core/src/transport.rs` |
| [x] | 32.257 | `BLE_RECONNECT_FAST_DELAY_US` = `500000` | `modules/transport/src/comms_ble.c:44` | `crates/control/src/comms_ble.rs` |
| [x] | 32.258 | `BLE_RECONNECT_SLOW_DELAY_US` = `2000000` | `modules/transport/src/comms_ble.c:45` | `crates/control/src/comms_ble.rs` |
| [x] | 32.259 | `BLE_RSSI_POLL_INTERVAL_MS` = `1000` | `modules/transport/src/comms_ble.c:48` | `crates/control/src/comms_ble.rs` |

## 33. Every wait and timer with a number

Collected by script. The text is the source line.

| Done | ID | Feature | C++ | Rust location / status |
| --- | --- | --- | --- | --- |
| [x] | 33.1 | `vTaskDelay(pdMS_TO_TICKS(1))` | `src/charge/adc/charge_driver_adc.c:44` | `crates/services/src/charge/adc.rs` |
| [x] | 33.2 | `vTaskDelay(pdMS_TO_TICKS(30))` | `src/display/slint_display.cpp:252` | `crates/screens/src/display/slint_display.rs` |
| [x] | 33.3 | `ESP_ERROR_CHECK(xSemaphoreTake(panel_ready, pdMS_TO_TICKS(5000)) == pdTRUE ? ESP_OK : ESP_ERR_TIMEOUT)` | `src/display/slint_display.cpp:330` | `crates/screens/src/display/slint_display.rs` |
| [x] | 33.4 | `ESP_ERROR_CHECK(xSemaphoreTake(first_frame_complete, pdMS_TO_TICKS(5000)) == pdTRUE ? ESP_OK : ESP_ERR_TIMEOUT` | `src/display/slint_display.cpp:351` | `crates/screens/src/display/slint_display.rs` |
| [x] | 33.5 | `vTaskDelay(pdMS_TO_TICKS(10))` | `src/display/slint_display.cpp:364` | `crates/screens/src/display/slint_display.rs` |
| [x] | 33.6 | `vTaskDelay(pdMS_TO_TICKS(100))` | `src/display/slint_display.cpp:370` | `crates/screens/src/display/slint_display.rs` |
| [x] | 33.7 | `esp_timer_start_once(calibration_timer, 100 * 1000)` | `src/haptic/drv2605/haptic_driver_drv2605.cpp:142` | `crates/drivers/src/drv2605.rs` |
| [x] | 33.8 | `vTaskDelay(pdMS_TO_TICKS(50))` | `src/haptic/drv2605/haptic_driver_drv2605.cpp:154` | `crates/drivers/src/drv2605.rs` |
| [x] | 33.9 | `vTaskDelay(pdMS_TO_TICKS(10))` | `src/haptic/drv2605/haptic_driver_drv2605.cpp:162` | `crates/drivers/src/drv2605.rs` |
| [x] | 33.10 | `vTaskDelay(pdMS_TO_TICKS(10)); // Small delay to ensure stop command is processed` | `src/haptic/drv2605/haptic_driver_drv2605.cpp:228` | `crates/drivers/src/drv2605.rs` |
| [x] | 33.11 | `vTaskDelay(pdMS_TO_TICKS(50))` | `src/imu/qmi8658/imu_driver_qmi8658.cpp:139` | `crates/drivers/src/qmi8658.rs`. Not needed |
| [x] | 33.12 | `xTaskDelayUntil(&peripheral_power_started, pdMS_TO_TICKS(50))` | `src/main.c:90` | `crates/app/src/boot.rs` |
| [x] | 33.13 | `ESP_ERROR_CHECK(xSemaphoreTake(imu_finished, pdMS_TO_TICKS(5000)) == pdTRUE ? ESP_OK : ESP_ERR_TIMEOUT)` | `src/main.c:123` | `crates/app/src/boot.rs` |
| [x] | 33.14 | `vTaskDelay(pdMS_TO_TICKS(5))` | `src/remote/connection.c:260` | `crates/control/src/service.rs` |
| [x] | 33.15 | `vTaskDelay(pdMS_TO_TICKS(10)); // Small delay to ensure stop command is processed` | `src/remote/haptic.c:55` | `crates/services/src/haptic.rs` |
| [x] | 33.16 | `xSemaphoreTake(device_cache_mutex, portMAX_DELAY)` | `src/remote/i2c.c:60` | `crates/services/src/i2c.rs` |
| [x] | 33.17 | `vTaskDelay(pdMS_TO_TICKS(50))` | `src/remote/imu.c:114` | `crates/services/src/imu.rs` |
| [x] | 33.18 | `vTaskDelay(pdMS_TO_TICKS(10))` | `src/remote/imu.c:152` | `crates/services/src/imu.rs` |
| [x] | 33.19 | `esp_timer_start_once(led_startup_off_timer, 3000 * 1000)` | `src/remote/led.c:287` | `crates/services/src/led.rs` |
| [x] | 33.20 | `vTaskDelay(pdMS_TO_TICKS(10)); // Allow time for LEDs to turn off` | `src/remote/led.c:455` | `crates/services/src/led.rs` |
| [x] | 33.21 | `vTaskDelay(pdMS_TO_TICKS(20))` | `src/remote/orchestrator.c:18` | `crates/services/src/console.rs` |
| [x] | 33.22 | `vTaskDelay(pdMS_TO_TICKS(10))` | `src/remote/powermanagement.c:209` | `crates/services/src/powermanagement.rs` |
| [x] | 33.23 | `vTaskDelay(pdMS_TO_TICKS(10))` | `src/remote/powermanagement.c:420` | `crates/services/src/powermanagement.rs` |
| [x] | 33.24 | `vTaskDelay(pdMS_TO_TICKS(10))` | `src/remote/powermanagement.c:444` | `crates/services/src/powermanagement.rs` |
| [x] | 33.25 | `vTaskDelay(pdMS_TO_TICKS(1000)); // Delay to allow effects to finish` | `src/remote/powermanagement.c:448` | `crates/services/src/powermanagement.rs` |
| [x] | 33.26 | `vTaskDelay(pdMS_TO_TICKS(500))` | `src/remote/powermanagement.c:477` | `crates/services/src/powermanagement.rs` |
| [x] | 33.27 | `vTaskDelay(pdMS_TO_TICKS(100))` | `src/remote/powermanagement.c:582` | `crates/services/src/powermanagement.rs` |
| [x] | 33.28 | `vTaskDelay(pdMS_TO_TICKS(50)); // Allow time for peripherals to initialize` | `src/remote/powermanagement.c:623` | `crates/services/src/powermanagement.rs` |
| [x] | 33.29 | `vTaskDelay(pdMS_TO_TICKS(20))` | `src/remote/radio_session.c:56` | `crates/services/src/radio_session.rs` |
| [x] | 33.30 | `vTaskDelay(pdMS_TO_TICKS(20))` | `src/remote/radio_session.c:79` | `crates/services/src/radio_session.rs` |
| [x] | 33.31 | `vTaskDelay(pdMS_TO_TICKS(20))` | `src/remote/radio_session.c:117` | `crates/services/src/radio_session.rs` |
| [x] | 33.32 | `if (xQueueReceive(requests, &request, portMAX_DELAY) == pdTRUE) {` | `src/remote/radio_session.c:139` | `crates/services/src/radio_session.rs` |
| [x] | 33.33 | `return xSemaphoreTake(channel_mutex, pdMS_TO_TICKS(1000)) == pdTRUE` | `src/remote/receiver.c:200` | `crates/control/src/receiver.rs`. Not needed |
| [x] | 33.34 | `if (xSemaphoreTake(queue_mutex, pdMS_TO_TICKS(1000)) != pdTRUE)` | `src/remote/receiver.c:303` | `crates/control/src/receiver.rs` |
| [x] | 33.35 | `vTaskDelay(pdMS_TO_TICKS(5))` | `src/remote/receiver.c:341` | `crates/control/src/receiver.rs` |
| [x] | 33.36 | `if (xSemaphoreTake(queue_mutex, pdMS_TO_TICKS(1000)) != pdTRUE)` | `src/remote/receiver.c:350` | `crates/control/src/receiver.rs` |
| [x] | 33.37 | `vTaskDelay(pdMS_TO_TICKS(10))` | `src/remote/remoteinputs.c:290` | `crates/control/src/remoteinputs.rs` |
| [x] | 33.38 | `esp_timer_start_once(double_hold_timer, DOUBLE_HOLD_MS * 1000)` | `src/remote/remoteinputs.c:359` | `crates/control/src/remoteinputs.rs` |
| [x] | 33.39 | `if (xSemaphoreTake(timer_mutex, portMAX_DELAY) == pdTRUE) {` | `src/remote/sleep_timer.c:17` | `crates/services/src/sleep_timer.rs`. Not needed |
| [x] | 33.40 | `if (!timer_mutex \|\| xSemaphoreTake(timer_mutex, portMAX_DELAY) != pdTRUE) {` | `src/remote/sleep_timer.c:34` | `crates/services/src/sleep_timer.rs`. Not needed |
| [x] | 33.41 | `ESP_ERROR_CHECK(esp_timer_start_once(sleep_timer, duration_ms * 1000))` | `src/remote/sleep_timer.c:53` | `crates/services/src/sleep_timer.rs` |
| [x] | 33.42 | `vTaskDelay(pdMS_TO_TICKS(5000))` | `src/remote/test_mode.c:16` | `crates/control/src/test_mode.rs` |
| [x] | 33.43 | `vTaskDelay(pdMS_TO_TICKS(15))` | `src/remote/test_mode.c:71` | `crates/control/src/test_mode.rs` |
| [x] | 33.44 | `vTaskDelay(pdMS_TO_TICKS(5))` | `src/remote/transmitter.c:276` | `crates/control/src/transmitter.rs` |
| [x] | 33.45 | `vTaskDelay(pdMS_TO_TICKS(5))` | `src/remote/wake_button_sampler.c:138` | `crates/services/src/wake_button_sampler.rs` |
| [x] | 33.46 | `vTaskDelay(pdMS_TO_TICKS(100))` | `src/remote/wifi.c:160` | `crates/net/src/wifi.rs` |
| [x] | 33.47 | `if (xTaskGetTickCount() - started >= pdMS_TO_TICKS(1000)) {` | `src/remote/wifi.c:538` | `crates/core/src/wifi.rs` |
| [x] | 33.48 | `vTaskDelay(pdMS_TO_TICKS(10))` | `src/remote/wifi.c:542` | `crates/core/src/wifi.rs` |
| [x] | 33.49 | `if (!radio_mutex \|\| xSemaphoreTake(radio_mutex, pdMS_TO_TICKS(1000)) != pdTRUE)` | `src/remote/wifi.c:600` | `crates/core/src/wifi.rs` |
| [x] | 33.50 | `vTaskDelay(pdMS_TO_TICKS(50))` | `src/screens/imu_calibration_screen.cpp:77` | `crates/screens/src/screens/imu_calibration_screen.rs` |
| [x] | 33.51 | `vTaskDelay(pdMS_TO_TICKS(50))` | `src/screens/imu_calibration_screen.cpp:123` | `crates/screens/src/screens/imu_calibration_screen.rs` |
| [x] | 33.52 | `vTaskDelay(pdMS_TO_TICKS(30))` | `src/screens/input_calibration_screen.cpp:187` | `crates/screens/src/screens/input_calibration_screen.rs` |
| [x] | 33.53 | `vTaskDelay(pdMS_TO_TICKS(100))` | `src/screens/update_screen.cpp:350` | `crates/screens/src/screens/update_screen.rs` |
| [x] | 33.54 | `if (xQueueReceive(requests, &request, pdMS_TO_TICKS(1000)) != pdTRUE) {` | `src/screens/wifi_screen.cpp:106` | `crates/screens/src/screens/wifi_screen.rs` |
| [x] | 33.55 | `xSemaphoreTake(mutex, portMAX_DELAY)` | `modules/game_store/src/game_store.c:24` | `crates/storage/src/game_store.rs`. Not needed |
| [x] | 33.56 | `vTaskDelay(pdMS_TO_TICKS(10))` | `modules/ota/src/update_client.c:295` | `crates/net/src/update.rs` |
| [x] | 33.57 | `if (xSemaphoreTake(lock, pdMS_TO_TICKS(100)) != pdTRUE) {` | `modules/support/src/diagnostic_log.c:121` | `crates/services/src/diagnostic_log.rs` |
| [x] | 33.58 | `if (!lock \|\| xSemaphoreTake(lock, pdMS_TO_TICKS(100)) != pdTRUE)` | `modules/support/src/diagnostic_log.c:142` | `crates/services/src/diagnostic_log.rs` |
| [x] | 33.59 | `vTaskDelay(pdMS_TO_TICKS(100))` | `modules/transport/src/comms_ble.c:74` | `crates/control/src/comms_ble.rs` |
| [x] | 33.60 | `vTaskDelay(pdMS_TO_TICKS(200))` | `modules/transport/src/comms_ble.c:606` | `crates/control/src/comms_ble.rs` |
| [x] | 33.61 | `vTaskDelay(pdMS_TO_TICKS(400))` | `modules/transport/src/comms_ble.c:640` | `crates/control/src/comms_ble.rs` |
| [x] | 33.62 | `if (xSemaphoreTake(host_queue_mutex, pdMS_TO_TICKS(1000)) != pdTRUE)` | `modules/transport/src/comms_ble.c:698` | `crates/control/src/comms_ble.rs`. Not needed |
| [x] | 33.63 | `if (xSemaphoreTake(tx_mutex, pdMS_TO_TICKS(1000)) != pdTRUE) {` | `modules/transport/src/comms_ble.c:701` | `crates/control/src/comms_ble.rs`. Not needed |
| [x] | 33.64 | `vTaskDelay(pdMS_TO_TICKS(10))` | `modules/transport/src/comms_ble.c:713` | `crates/control/src/comms_ble.rs` |
| [x] | 33.65 | `vTaskDelay(pdMS_TO_TICKS(100))` | `modules/transport/src/comms_ble.c:723` | `crates/control/src/comms_ble.rs` |
| [x] | 33.66 | `vTaskDelay(pdMS_TO_TICKS(100))` | `modules/transport/src/comms_ble.c:737` | `crates/control/src/comms_ble.rs` |

## 34. Every UI timer and animation

Collected by script. These live in the shared .slint files.

| Done | ID | Feature | C++ | Rust location / status |
| --- | --- | --- | --- | --- |
| [x] | 34.1 | `interval: 100ms; running: true;` | `src/slint/app-window.slint:318` | Shared |
| [x] | 34.2 | `interval: 1000ms; running: UiState.screen == Screen.about;` | `src/slint/app-window.slint:324` | Shared |
| [x] | 34.3 | `interval: 1000ms; running: UiState.screen == Screen.extras;` | `src/slint/app-window.slint:330` | Shared |
| [x] | 34.4 | `property <duration> snap-duration: 250ms;` | `src/slint/app-window.slint:369` | Shared |
| [x] | 34.5 | `root.previous-screen == Screen.charge) ? 0ms : root.snap-duration;` | `src/slint/app-window.slint:377` | Shared |
| [x] | 34.6 | `root.snap-duration = 250ms;` | `src/slint/app-window.slint:421` | Shared |
| [x] | 34.7 | `interval: 20ms; running: !root.screen-loaded;` | `src/slint/app-window.slint:452` | Shared |
| [x] | 34.8 | `interval: 250ms; running: root.is-animating;` | `src/slint/app-window.slint:460` | Shared |
| [x] | 34.9 | `interval: 300ms; running: active-screen == Screen.splash && UiState.splash-visible && !UiState.splash-minimum-elapsed;` | `src/slint/app-window.slint:469` | Shared |
| [x] | 34.10 | `root.snap-duration = (1.0 + root.view-drag) * 250ms;` | `src/slint/app-window.slint:601` | Shared |
| [x] | 34.11 | `root.snap-duration = -root.view-drag * 250ms;` | `src/slint/app-window.slint:604` | Shared |
| [x] | 34.12 | `root.snap-duration = -root.view-drag * 250ms;` | `src/slint/app-window.slint:610` | Shared |
| [x] | 34.13 | `interval: 1200ms; running: false;` | `src/slint/ui/about.slint:111` | Shared |
| [x] | 34.14 | `interval: 20ms; running: root.focus-pending && f-scope.accepts-input;` | `src/slint/ui/app-button.slint:23` | Shared |
| [x] | 34.15 | `in property <duration> hold-duration: 800ms;` | `src/slint/ui/app-button.slint:35` | Shared |
| [x] | 34.16 | `animate background { duration: 150ms; }` | `src/slint/ui/app-chip.slint:33` | Shared |
| [x] | 34.17 | `animate border-color { duration: 150ms; }` | `src/slint/ui/app-chip.slint:34` | Shared |
| [x] | 34.18 | `animate background { duration: 150ms; }` | `src/slint/ui/app-switch.slint:19` | Shared |
| [x] | 34.19 | `animate x { duration: 150ms; easing: ease-out; }` | `src/slint/ui/app-switch.slint:32` | Shared |
| [x] | 34.20 | `interval: 20ms; running: root.focus-pending && keys.accepts-input;` | `src/slint/ui/charge.slint:24` | Shared |
| [x] | 34.21 | `interval: 500ms; running: false;` | `src/slint/ui/color-slider.slint:144` | Shared |
| [x] | 34.22 | `interval: 5s; running: root.active;` | `src/slint/ui/display-test.slint:39` | Shared |
| [x] | 34.23 | `Timer { interval: 33ms; running: root.active && root.error == ""; triggered => { root.tick(); } }` | `src/slint/ui/game.slint:28` | Shared |
| [x] | 34.24 | `interval: 280ms; running: root.focus-primary;` | `src/slint/ui/input-calibration.slint:29` | Shared |
| [x] | 34.25 | `hold-duration: 600ms;` | `src/slint/ui/keyboard.slint:13` | Shared |
| [x] | 34.26 | `interval: 100ms; running: row * 3 + col == 11 && key-button.hold-active;` | `src/slint/ui/keyboard.slint:64` | Shared |
| [x] | 34.27 | `interval: 20ms; running: root.initial-focus-pending && root.navigation-active` | `src/slint/ui/page.slint:40` | Shared |
| [x] | 34.28 | `property <duration> snap-duration: 250ms;` | `src/slint/ui/pager.slint:56` | Shared |
| [x] | 34.29 | `self.snap-duration = (1.0 - self.drag-offset / self.width) * 250ms;` | `src/slint/ui/pager.slint:69` | Shared |
| [x] | 34.30 | `self.snap-duration = (1.0 + self.drag-offset / self.width) * 250ms;` | `src/slint/ui/pager.slint:72` | Shared |
| [x] | 34.31 | `self.snap-duration = Math.abs(self.drag-offset / self.width) * 250ms;` | `src/slint/ui/pager.slint:75` | Shared |
| [x] | 34.32 | `self.snap-duration = Math.abs(self.drag-offset / self.width) * 250ms;` | `src/slint/ui/pager.slint:83` | Shared |
| [x] | 34.33 | `animate x { duration: root.dragging ? 0ms : root.snap-duration; easing: ease-out; }` | `src/slint/ui/pager.slint:109` | Shared |
| [x] | 34.34 | `interval: 200ms; running: true;` | `src/slint/ui/processing-overlay.slint:9` | Shared |
| [x] | 34.35 | `interval: 350ms; running: root.searching;` | `src/slint/ui/rssi-indicator.slint:64` | Shared |

## 35. Log tags

Tags must stay the same, also on the console.

| Done | ID | Feature | C++ | Rust location / status |
| --- | --- | --- | --- | --- |
| [x] | 35.1 | `PUBREMOTE-CHARGE_DRIVER_ADC` | `src/charge/adc/charge_driver_adc.c:9` | `crates/services/src/charge/adc.rs` |
| [x] | 35.2 | `PUBREMOTE-CHARGE_DRIVER_AXP2101` | `src/charge/axp2101/charge_driver_axp2101.cpp:15` | `crates/drivers/src/axp2101.rs` |
| [x] | 35.3 | `PUBREMOTE-CHARGE-DRIVER` | `src/charge/charge_driver.c:10` | `crates/services/src/charge/charge_driver.rs` |
| [x] | 35.4 | `PUBREMOTE-CHARGE_TIME` | `src/charge/charge_time.c:11` | `crates/services/src/charge/charge_time.rs` |
| [x] | 35.5 | `PUBREMOTE-CHARGE_DRIVER_SY6970` | `src/charge/sy6970/charge_driver_sy6970.cpp:18` | `crates/drivers/src/sy6970.rs` |
| [x] | 35.6 | `PUBREMOTE-DISPLAY-DRIVER` | `src/display/display_driver.c:3` | `crates/drivers/src/panel.rs` |
| [x] | 35.7 | `PUBREMOTE-GC9A01` | `src/display/gc9a01/display_driver_gc9a01.c:9` | `crates/drivers/src/panel.rs` |
| [x] | 35.8 | `PUBREMOTE-PANEL` | `src/display/panel.cpp:33` | `crates/drivers/src/panel.rs`, `crates/drivers/src/touch.rs` |
| [x] | 35.9 | `PUBREMOTE-SH8601` | `src/display/sh8601/display_driver_sh8601.c:12` | `crates/drivers/src/panel.rs` |
| [x] | 35.10 | `PUBREMOTE-SLINT-DISPLAY` | `src/display/slint_display.cpp:23` | `crates/screens/src/display/slint_display.rs` |
| [x] | 35.11 | `PUBREMOTE-HAPTIC_DRIVER_DRV2605` | `src/haptic/drv2605/haptic_driver_drv2605.cpp:9` | `crates/drivers/src/drv2605.rs` |
| [x] | 35.12 | `PUBREMOTE-HAPTIC` | `src/haptic/haptic_driver.c:7` | `crates/services/src/haptic.rs` |
| [x] | 35.13 | `PUBREMOTE-IMU` | `src/imu/imu_driver.c:8` | `crates/services/src/imu.rs` |
| [x] | 35.14 | `PUBREMOTE-IMU_DRIVER_QMI8658` | `src/imu/qmi8658/imu_driver_qmi8658.cpp:14` | `crates/drivers/src/qmi8658.rs` |
| [x] | 35.15 | `PUBREMOTE-MAIN` | `src/main.c:34` | C++ never prints with it |
| [x] | 35.16 | `PUBREMOTE-ADC` | `src/remote/adc.c:9` | `crates/control/src/adc.rs` |
| [x] | 35.17 | `PUBREMOTE-BUZZER` | `src/remote/buzzer.c:20` | `crates/services/src/buzzer.rs` |
| [x] | 35.18 | `PUBREMOTE-CONNECTION` | `src/remote/connection.c:24` | `crates/control/src/connection.rs` |
| [x] | 35.19 | `PUBREMOTE-CONSOLE` | `src/remote/console.c:33` | `crates/services/src/console.rs` |
| [x] | 35.20 | `PUBREMOTE-GPIO_DETECTION` | `src/remote/gpio_detection.c:3` | C++ never prints with it |
| [x] | 35.21 | `PUBREMOTE-HAPTIC` | `src/remote/haptic.c:11` | `crates/services/src/haptic.rs` |
| [x] | 35.22 | `PUBREMOTE-I2C` | `src/remote/i2c.c:10` | `crates/services/src/i2c.rs` |
| [x] | 35.23 | `PUBREMOTE-IMU` | `src/remote/imu.c:17` | `crates/services/src/imu.rs` |
| [x] | 35.24 | `PUBREMOTE-LED` | `src/remote/led.c:24` | `crates/services/src/led.rs` |
| [x] | 35.25 | `PUBREMOTE-PAIRING` | `src/remote/pairing.c:12` | `crates/control/src/pairing.rs` |
| [x] | 35.26 | `PUBREMOTE-POWERMANAGEMENT` | `src/remote/powermanagement.c:38` | `crates/services/src/powermanagement.rs` |
| [x] | 35.27 | `PUBREMOTE-RADIO_SESSION` | `src/remote/radio_session.c:23` | `crates/services/src/radio_session.rs` |
| [x] | 35.28 | `PUBREMOTE-RECEIVER` | `src/remote/receiver.c:27` | `crates/control/src/receiver.rs` |
| [x] | 35.29 | `PUBREMOTE-REMOTEINPUTS` | `src/remote/remoteinputs.c:36` | `crates/control/src/remoteinputs.rs` |
| [x] | 35.30 | `PUBREMOTE-SETTINGS` | `src/remote/settings.c:25` | `crates/control/src/boards.rs`, `crates/settings/src/records.rs` |
| [x] | 35.31 | `PUBREMOTE-SLEEP_TIMER` | `src/remote/sleep_timer.c:9` | `crates/services/src/sleep_timer.rs` |
| [x] | 35.32 | `PUBREMOTE-STARTUP` | `src/remote/startup.c:4` | C++ never prints with it |
| [x] | 35.33 | `TEST_MODE` | `src/remote/test_mode.c:13` | `crates/control/src/test_mode.rs` |
| [x] | 35.34 | `PUBREMOTE-TRANSMITTER` | `src/remote/transmitter.c:25` | `crates/control/src/transmitter.rs` |
| [x] | 35.35 | `PUBREMOTE-VEHICLE_STATE` | `src/remote/vehicle_state.c:11` | `crates/services/src/vehicle_state.rs` |
| [x] | 35.36 | `PUBMOTE-WIFI` | `src/remote/wifi.c:16` | `crates/net/src/wifi.rs` |
| [x] | 35.37 | `PUBREMOTE-ABOUT_SCREEN` | `src/screens/about_screen.cpp:16` | `crates/screens/src/screens/about_screen.rs` |
| [x] | 35.38 | `PUBREMOTE-BOARDS_SCREEN` | `src/screens/boards_screen.cpp:9` | `crates/screens/src/screens/boards_screen.rs` |
| [x] | 35.39 | `PUBREMOTE-CHARGE_SCREEN` | `src/screens/charge_screen.cpp:17` | `crates/screens/src/screens/charge_screen.rs` |
| [x] | 35.40 | `PUBREMOTE-IMU_CALIBRATION_SCREEN` | `src/screens/imu_calibration_screen.cpp:14` | `crates/screens/src/screens/imu_calibration_screen.rs`, `crates/services/src/imu.rs` |
| [x] | 35.41 | `PUBREMOTE-INPUT_CALIBRATION_SCREEN` | `src/screens/input_calibration_screen.cpp:19` | `crates/screens/src/screens/input_calibration_screen.rs` |
| [x] | 35.42 | `PUBREMOTE-MENU_SCREEN` | `src/screens/menu_screen.cpp:19` | `crates/screens/src/screens/menu_screen.rs` |
| [x] | 35.43 | `PUBREMOTE-PAIRING_SCREEN` | `src/screens/pairing_screen.cpp:15` | `crates/screens/src/screens/pairing_screen.rs` |
| [x] | 35.44 | `PUBREMOTE-SETTINGS_SCREEN` | `src/screens/settings_screen.cpp:13` | `crates/screens/src/screens/settings_screen.rs` |
| [x] | 35.45 | `PUBREMOTE-STATS_SCREEN` | `src/screens/stats_screen.cpp:30` | `crates/screens/src/screens/stats_screen.rs` |
| [x] | 35.46 | `PUBREMOTE-UPDATE_SCREEN` | `src/screens/update_screen.cpp:25` | `crates/screens/src/screens/update_screen.rs` |
| [x] | 35.47 | `PUBMOTE-OTA` | `modules/ota/src/update_client.c:16` | `crates/net/src/update.rs` |
| [x] | 35.48 | `PUBREMOTE-SETTINGS-STORE` | `modules/settings_store/src/settings_store.c:6` | `crates/settings/src/store.rs` |
| [x] | 35.49 | `PUBREMOTE-CALLBACK_REGISTRY` | `modules/support/src/callback_registry.c:4` | `crates/services/src/callback_registry.rs` |
| [x] | 35.50 | `PUBREMOTE-MEM` | `modules/support/src/mem_debug.c:8` | `crates/services/src/mem_debug.rs` |
| [x] | 35.51 | `PUBREMOTE-BLE-DRV` | `modules/transport/src/comms_ble.c:18` | `crates/control/src/comms_ble.rs` |
| [x] | 35.52 | `PUBREMOTE-ESPNOW-DRV` | `modules/transport/src/espnow.c:11` | `crates/control/src/espnow.rs` |
