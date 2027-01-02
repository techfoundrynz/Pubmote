# Architecture

The firmware is a bare-metal Rust program for the ESP32-S3. It uses `esp-hal` for the chip,
[Embassy](https://embassy.dev) for async tasks and [Slint](slint.md) for the screens. There is no FreeRTOS and no
ESP-IDF, except for the bootloader and Espressif's radio libraries.

This page says how the firmware is built up and where to add what. [Design choices](design-choices.md) says why.

- [Crates and layers](#crates-and-layers)
- [Executors and tasks](#executors-and-tasks)
- [Shared state](#shared-state)
- [Start](#start)
- [From the stick to the board](#from-the-stick-to-the-board)
- [Sharing the radio](#sharing-the-radio)
- [Display](#display)
- [Storage](#storage)
- [Power and sleep](#power-and-sleep)
- [Watchdogs, panics and the log](#watchdogs-panics-and-the-log)
- [The same code on a computer](#the-same-code-on-a-computer)
- [Where to add what](#where-to-add-what)

## Crates and layers

Each layer is a crate in `firmware/crates`. A crate may only use the crates in the last column. Cargo enforces that, and
`firmware/tests/tools/check_boundaries.py` checks the table and the rules below.

| Crate | Folder | Its one job | May use |
| --- | --- | --- | --- |
| `pm-board` | `board` | The constants of the board, read from `firmware/boards/<board>.toml` | - |
| `pm-core` | `core` | Logic without hardware and without waiting: packets, stick curve, filters, estimates, decisions | board |
| `pm-hal` | `hal` | The chip: executors, time, pins, buses, radio driver, flash, NVS, core dumps, sleep. One version for the remote (`src/esp`), one for the computer (`src/host`) | board, core |
| `pm-drivers` | `drivers` | One module for each external chip: panels, touch, chargers, motion sensor, vibration | board, core, hal |
| `pm-storage` | `storage` | Formats in flash: LittleFS, installed games, update images | core, hal |
| `pm-settings` | `settings` | Settings and pairing data: types, defaults, migrations, saving, the JSON schema for the console | board, core, hal |
| `pm-control` | `control` | The control path: stick, button, transmitter, receiver, connection, pairing, ESP-NOW, Bluetooth, telemetry | board, core, hal, settings |
| `pm-net` | `net` | Wi-Fi station, IP, TLS, update download | board, core, hal, storage |
| `pm-services` | `services` | Power, charging, auto-off, LED, buzzer, vibration, motion sensor, console, diagnostics, sharing the radio | board, core, hal, drivers, storage, settings, control, net |
| `pm-lua` | `lua` | The Lua interpreter | core, hal |
| `pm-ui` | `ui` | The Rust code that Slint makes from `firmware/slint` | board |
| `pm-screens` | `screens` | Drawing, event loop, navigation, all screens, games | board, core, hal, drivers, settings, control, net, services, lua, ui |
| `pm-app` | `app` | Start order, list of tasks, connections between the layers, self-test | board, core, hal, storage, settings, control, net, services, screens, ui |
| `pubmote` | `firmware` | The program for the remote. A workspace of its own, because it is built for another processor | app, hal |

`firmware/simulator` holds the programs for the computer. They are workspaces of their own too.

Rules:

1. **A lower layer never calls a higher one.** It publishes state, or has a place for a function that `pm-app` fills in.
2. **Each piece of state has one owner.** Others read a copy or send a command.
3. **Decide first, then act.** A decision is a plain function in `pm-core`: state, input and time go in, the new
   state and the actions come out. The async task around it stays thin. So decisions can be tested without hardware.
4. No memory allocation for each packet, stick reading or frame.
5. Errors are `Result` values. Bad input never restarts the remote.

`check_boundaries.py` also checks these:

- Slint is only used in `pm-ui`, `pm-screens` and the self-test. Chip crates (`esp-*`) only in `pm-hal` and the program.
- `pm-core` does not use Embassy. It has no clock: time is an argument.
- Tasks are only started in `app/src/tasks.rs` and `app/src/boot.rs`. Only `pm_hal::exec` makes threads. The one
  exception is the TLS thread of an update.
- The control path waits with `pm_hal::time`, which counts whole ticks, not with `embassy_time`.
- No `Arc` and no atomics on the heap, because the heap can be in PSRAM.
- The two radio links (`espnow.rs`, `comms_ble.rs`) only carry bytes. They know no packets and no telemetry.
- Settings, telemetry and the connection state have no public statics.
- Each source file belongs to a crate through a `mod` line.

### Hooks upwards

| Hook | Filled in | Goes to |
| --- | --- | --- |
| `pm_control::events::ControlEvents` | `boot.rs`, `connect_layers` | auto-off timer, pairing screen, connection alerts, settings page |
| `power_management_set_display_off` | `boot.rs`, `connect_layers` | the display, before deep sleep |
| `ButtonHooks` | `tasks.rs` | auto-off timer, vibration, the UI |
| `ConsoleHooks` | `tasks.rs` | splash screen, frame counter, further commands |

## Executors and tasks

An async task has no stack of its own. It gives up the processor at each `.await`. An *executor* runs many tasks on one
thread, one after the other. The threads belong to `esp-rtos`, the small scheduler that the radio libraries need anyway.
A higher number is a higher priority.

| Executor | Core | Priority | Stack | Longest step | What runs there |
| --- | --- | --- | --- | --- | --- |
| `Bluetooth` | 0 | 21 | 10 KB | - | The Bluetooth host. Starts when Bluetooth is first used |
| `Control` | 0 | 20 | 6 KB | 500 us | Stick, transmitter, receiver, connection |
| `System` | 0 | 5 | 12 KB | 5 ms | All other small tasks |
| `Worker` | 0 | 2 | 10 KB | - | Work that blocks: flash writes, starting the radio |
| `Ui` | 1 | 20 | 32 KB | a frame | Slint, all screens, the games |
| `Display` | 1 | 21 | 6 KB | a frame | Sends whole frames. Only starts on boards with `framebuffer = true` |

A step is the time between two `.await`. A task on `Control` or `System` never blocks: no flash write, no busy loop,
no long calculation. `exec::on_worker(..)` runs such work on `Worker` and waits for the result. A `Worker` job must
not wait for another `Worker` job. Work with a large stack gets a thread of its own for the time it runs
(`exec::run_blocking`, priority 1). Today that is only the TLS part of an update.

Nearly all tasks are permanent. Those that only run at times wait for a start signal. `app/src/tasks.rs` lists them:

| Executor | Task | When it runs |
| --- | --- | --- |
| `Control` | `thumbstick_task` | every 10 ms |
| `Control` | `transmitter_task` | every 20 ms |
| `Control` | `receiver_task` | on a packet |
| `Control` | `connection_task` | every 20 ms |
| `Control` | `stick_navigation_task` | every 30 ms: moves the focus on the screen |
| `System` | `power_management_task` | every 100 ms and on a request; battery and charger every second |
| `System` | `buttons_task` | every 5 ms |
| `System` | `imu_task` | every 50 ms |
| `System` | `vehicle_monitor_task` | every 100 ms and when the connection changes: duty cycle warning, connection alerts |
| `System` | `led_task`, `buzzer_task`, `haptic_task` | while there is something to show or play |
| `System` | `panel_task` | starts the panel, then reads the touch controller |
| `System` | `sleep_timer_task`, `restart_task`, `log::writer`, `console_task` | on an event |
| `System` | `radio_session_task`, `update_screen_task`, `wifi_screen_task` | on a request |
| `System` | `wifi_task`, `net_driver_task`, `net_task` | while Wi-Fi is on |
| `Worker` | `settings_save_task` | when pairing data has changed |
| `Ui` | `ui_task` | on an event, a touch or for a frame |
| `Display` | `present_task` | for a frame, with a framebuffer |

For tests there are also `test_mode_task`, `mem_debug_task` and `selftest_task`.

To stop a task of the board link, `control/src/service.rs` sets a flag and waits up to 1 s for the end of its loop. The
task itself stays and can start again.

## Shared state

| State | Owner | How others use it |
| --- | --- | --- |
| Settings, calibration, pins, paired boards | `settings/src/state.rs` | `settings_get_*` copies one record, `settings_snapshot` all of them |
| Telemetry, battery | `control/src/stats.rs` | `stats_snapshot` copies it. `stats_register_update_cb` reports changes |
| Connection and pairing state | `control/src/connection.rs`, `pairing.rs` | functions to read; two reads are no common snapshot |
| Stick position | `control/src/remoteinputs.rs`, `input_router.rs` | a copy. The router decides whether the stick belongs to the board, the menu or a game |
| Panel | the UI loop in `screens/src/display/ui_loop.rs`, or `present_task` with a framebuffer | brightness, rotation and sleep are requests that it handles between two frames |
| Slint window | the `Ui` executor | other tasks use `invoke_from_event_loop` |
| Charger, motion sensor, vibration chip | one service each, behind an async mutex | copies of the last reading |
| What the user feels | `services/src/haptic.rs` | `haptic_alert` for riding and connection alerts, `haptic_vibrate`, `haptic_tap` for a click, `haptic_tick` for a step of the stick. The first one wins and ignores the setting **UI haptics**, which is only checked there |
| Connection alerts | `services/src/connection_alerts.rs`, run by `vehicle_monitor_task` | They wait for a riding alert to end, and up to 1 s for another sound, then tell the state of that moment, at most one in 1.5 s. If the other sound goes on, they only vibrate |
| Lock of the board | `control/src/lock.rs`, with the decisions in `core/src/control/lock.rs` | The page that covers all others asks it every 0.2 s what to show, and `services/src/board_alarm.rs` when to ring |
| Flash | the caller, on `Worker` | `exec::on_worker` |

Three kinds of locks:

- `pm_hal::sync::Critical`: interrupts off for a few instructions, to copy a small value.
- `pm_hal::sync::Mutex`: a lock with priority inheritance. Hold it for microseconds, never across an `.await`.
- `embassy_sync` mutex: for a device that is used across an `.await`.

Between tasks: `Signal` for the newest value, `Channel` for a queue. A full queue never blocks the sender.

## Start

The ROM starts the bootloader, and the bootloader starts the selected app slot. Then:

1. `hal/src/esp/boot.rs`: clocks, a watchdog of 9 s, PSRAM with its tuning, the copy of the code to PSRAM, heap,
   scheduler, second core, check of the last core dump. Then it starts the thread `main`.
2. `app_main` in `app/src/boot.rs` runs on that thread. It may block. It
   1. connects the layers, releases the pins held in sleep, and switches on the power of the sensors
   2. loads the settings
   3. starts `System`, `Control` and `Worker`
   4. checks why the remote woke. After a wake that was not meant it sleeps again here, before the charger starts
   5. starts ADC, buzzer, LED and power management
   6. starts panel and vibration; from here the start counts as wanted, with sound and vibration
   7. starts the stick and mounts the game storage
   8. starts the UI and the motion sensor at the same time, and waits for the first frame
   9. starts the radio and connects to the board
   10. starts the console and logs `Boot complete`

The thread `main` ends there.

## From the stick to the board

```text
ADC -> thumbstick_task -> stick position -> transmitter_task -> ESP-NOW or Bluetooth -> board
       10 ms              one copy          20 ms

board -> ESP-NOW or Bluetooth -> queue (10) -> receiver_task -> telemetry -> connection_task, screens
```

- **Stick**: `thumbstick_task` reads the ADC, and `core/src/stick` applies calibration, dead zone, expo and inversion. A
  failed reading keeps the last value for 200 ms, then the stick is neutral (`core/src/stick_guard.rs`).
  `transmitter_task` also reads it right before each packet, so the position in a packet is never an old one.
- **Router**: while a menu or a game uses the stick, the board gets neutral.
- **Transmitter**: `core/src/control/transmitter.rs` decides what is due, `control/src/transmitter.rs` sends it.
  - ESP-NOW: a packet every 20 ms. If nothing changed and the link is up, one every 100 ms. A failed send is tried again
    after 5 ms.
  - Bluetooth: at least 20 ms between packets, and one every 100 ms if nothing changed. After a failed write it pauses
    100 ms. At most six writes wait, so the board gets only a few old stick positions after a stall.
  - Requests about the lock, the lights and the BMS of the board go out only when no stick packet is due and the stick
    has not moved, one at a time. The Stats page asks for each once a second, at most five times. Without an answer it
    stops until the next connection. After an answer it asks every 5 s, and the pages **Board lights** and **BMS**
    every second for their own values. The lock is asked for on any page, every second while the board is locked.
    `core/src/control/reads.rs`, `lock.rs`, `lights.rs` and `bms.rs` decide this.
  - One packet has room for 24 cells of the BMS, so 50 cells take three. The remote asks for them 0.1 s apart, and only
    while the page **BMS** is open.
- **Receiver**: checks the secret code, updates the telemetry, answers pairing. While it looks for a board over
  ESP-NOW, it changes the channel every 200 ms, but stays on the saved channel for the first 3 s after a loss.
- **Connection**: without data for 1 s the state is "reconnecting", after 30 s the remote gives up.

Both links implement `CommsDriver` in `control/src/comms.rs`. Packet formats are in `core/src/protocol.rs`. The
board side is [`lib_pubmote`](https://github.com/techfoundrynz/express_accessories/tree/main/lib_pubmote).

## Sharing the radio

The board link and Wi-Fi cannot run at the same time. `services/src/radio_session.rs` is the only task that hands
the radio over, one request after the other:

1. Stop connection, transmitter and receiver.
2. Stop Bluetooth, or keep the Wi-Fi driver of ESP-NOW but stop using it.
3. Start Wi-Fi as a station, for a scan or an update.
4. Afterwards: stop Wi-Fi, start the old link, connect again if it was connected before.

A hand-over that fails half-way can be repeated. Other work that must not meet a hand-over, such as replacing the
paired boards, goes through the same queue.

[OTA updates](ota.md) describes the update itself.

## Display

`ui_task` runs the Slint event loop. The renderer draws line by line into small buffers in internal RAM, and DMA
sends them to the panel. There is no frame buffer. [Rendering performance](render-performance.md) explains it.

- `screens/src/display`: event loop, drawing, touch, brightness.
- `screens/src/screens`: one file for each page. It fills the page with values and handles its callbacks.
- `screens/src/ui/navigation.rs`: which page is open, and what happens on entering and leaving it.
- `firmware/slint/ui`: the look of the pages.

A Slint callback must not wait. It changes state or sends a command, and the answer comes back through
`invoke_from_event_loop`.

## Storage

Partitions, from `firmware/partitions.csv`:

| Name | Offset | Size | Content |
| --- | --- | --- | --- |
| `nvs` | 0x9000 | 20 KB | settings, paired boards, calibration, radio calibration |
| `otadata` | 0xE000 | 8 KB | which app slot starts |
| `app0`, `app1` | 0x10000, 0x700000 | 6.9 MB each | the firmware. An update writes the slot that is not running |
| `littlefs` | 0xDF0000 | 2 MB | games |
| `coredump` | 0xFF0000 | 64 KB | registers and stacks of the last crash |

- `hal/src/flash.rs` finds partitions and app slots. `hal/src/nvs_flash` is our own NVS in the format of ESP-IDF,
  `storage/src/littlefs` our own LittleFS.
- **A flash write stops both cores**, usually for about 45 ms when a sector is erased. So saves are rare, small, and
  run on `Worker`.
- Pairing data is saved in the background. `settings_flush().await` waits for that, and must come before a restart,
  sleep or an erase.

The memory for the program:

- Internal RAM holds stacks, DMA buffers, small blocks and everything with a lock. PSRAM holds blocks above 512 bytes,
  pictures, games and, if the board has enough of it, a copy of the program code.
- 32 KB of internal RAM is kept back for DMA and for the radio.

## Power and sleep

`services/src/powermanagement.rs` owns the battery, the charger and every way to turn the remote off. "Off" is deep
sleep.

- The way into sleep is one function, `enter_sleep_internal`: stop the link, display off, wait for the release of the
  button, save, stop the chips one after the other, power off the sensors, set the wake pins, sleep.
- The button and the interrupt pin of the charger wake the chip. A small program for the low-power coprocessor (ULP)
  then watches the button while the chip starts. Only a hold of 500 ms counts, anything shorter goes back to sleep.
- `core/src/wake.rs` decides why the remote woke, `core/src/battery.rs` when the battery is empty.
- Holding the button for 10 s turns the remote off, also if the UI hangs. Only a ride with live telemetry puts it off.

[Charging](charging.md) has the details about chargers, wake and shipping mode.

## Watchdogs, panics and the log

- **Task watchdog, 5 s**: each executor and the important tasks have an entry. A hanging one restarts the remote.
- **Interrupt watchdog**: interrupts blocked for 300 ms give a warning, the second time in a row a panic. After 3 s the
  hardware restarts the remote.
- **A panic** prints file, line and a backtrace, writes a core dump and restarts. The dump has registers and stacks,
  no heap. Of several crashes in a row during the start, only the first is kept.
- **The log** goes to a buffer, and a task writes it out. If the computer is too slow, lines are dropped and
  counted. The log never holds up a task.

[Development](development.md) says how to read the log, a backtrace and a core dump.

## The same code on a computer

`pm-hal` has a second version in `hal/src/host`. With it, all crates above run on the computer without changes.

- **Tests** are in the folder `tests` of each crate. `pm_hal::fake` gives a test the chip: `fake::start()` resets
  it, then the test sets pins, ADC values or I2C answers, and reads packets, flash or the picture on the panel. All
  tasks run on one thread, and the clock only moves when the test says so. A test of a 30 s timeout takes no time.
- **The simulator** starts `app_main` with the real clock, and adds models of the chips, of a board and of Wi-Fi
  networks. See [Simulator](simulator.md).

Neither shows real timing, stack use or radio behaviour. That needs a remote: [Hardware tests](hardware-tests.md).

## Where to add what

| You want to add | Do this |
| --- | --- |
| A board | A file in `firmware/boards`, see [Adding a board](adding-a-board.md) |
| A driver for a chip | A module in `pm-drivers` over the `embedded-hal` traits, and its choice in the service that uses it |
| A setting | Field and default in `settings/src/types.rs`, reading and saving in `records.rs`, and an entry in `schema.rs` for the web tool. See [Settings console](settings-console.md) |
| A page | A `.slint` file in `firmware/slint/ui`, a file in `screens/src/screens`, and an entry in `screens/src/ui/navigation.rs`. See [Slint](slint.md) |
| A packet or command to the board | The format in `core/src/protocol.rs`, sending in `control/src/commands.rs`, receiving in `receiver.rs`, and the board side in [`lib_pubmote`](https://github.com/techfoundrynz/express_accessories/tree/main/lib_pubmote) |
| A console command | `services/src/console.rs`. If it needs a higher crate, pass it in with `ConsoleHooks` |
| A background task | The `async fn` in the crate it belongs to, and its start in `app/src/tasks.rs` |
| A function for games | `screens/src/screens/game_api.rs`, see [Installable games](installable-games.md) |
| Logic with a decision in it | A function in `pm-core` with tests |
