# Design choices

Why the firmware is made the way it is. [Architecture](architecture.md) says how it is built up. Numbers were
measured with version 0.13.0 on a Pingumote, unless a line says otherwise.

- [Platform](#platform)
- [Tasks and layers](#tasks-and-layers)
- [Memory](#memory)
- [Start and PSRAM](#start-and-psram)
- [Control path and radio](#control-path-and-radio)
- [Storage](#storage)
- [Wi-Fi and updates](#wi-fi-and-updates)
- [Bootloader](#bootloader)
- [Display](#display)
- [Games](#games)
- [Power](#power)
- [Console, log and crash reports](#console-log-and-crash-reports)
- [Tests](#tests)
- [Optimisations and what they gave](#optimisations-and-what-they-gave)
- [Differences to firmware 0.12](#differences-to-firmware-012)

## Platform

**Bare-metal `esp-hal`, not Rust on top of ESP-IDF (`esp-idf-svc`).**

- Espressif pays developers for `esp-hal`. The `esp-idf-*` crates are a community effort, and support new versions of
  ESP-IDF late.
- With ESP-IDF, most of the firmware would stay C: FreeRTOS, drivers, NVS, TLS, Bluetooth.
- The build needs Cargo and Espressif's Rust toolchain, nothing else. No CMake, no component manager.
- The Slint fork runs without `std`.

What we pay for it:

- **We bring our own** NVS, LittleFS, choice of the app slot, core dump, console, log and PSRAM tuning. Each uses
  the formats of ESP-IDF, so the web tool, old settings and updates in both directions work.
- **A driver sets every register that it needs**, also those with a good reset value. The RTC domain, the pads and the
  clocks of the ADC keep their values through a restart, a crash and flashing, so a missing setting can stay hidden
  for months and then fail after a deep sleep. That is how the ADC first broke. The self-test clears that domain
  before its results count.
- `esp-radio` is a release candidate, and pinned with `=`. ADC, LEDC, RMT, USB, DMA, PSRAM and sleep in `esp-hal`
  are marked unstable. Read their changelog before an update.
- The compiler for the ESP32-S3 is a fork, and `core` and `alloc` are built from source.
- C code that is left: Espressif's radio libraries (only given out as binaries), the bootloader, and Lua.

## Tasks and layers

**Async tasks (Embassy), not one thread for each task.**

- Internal RAM is what the remote runs out of first. Async tasks share the stack of their executor. A new task costs
  a few hundred bytes, a thread several kilobytes.
- A task waits for an event and is woken by it. Nobody looks at flags 10 to 100 times per second.
- Drivers, network stack (`embassy-net`) and Bluetooth host (`trouble-host`) are made for it.
- Tests run all tasks on one thread with a clock that the test moves. Tests of timeouts are exact and quick.

The price: a task that does not reach its next `.await` holds up all others of its executor. So:

- **Five executors by urgency**, and a limit for one step: 500 us on `Control`, 5 ms on `System`. Self-test images, and
  builds with `PUBMOTE_DEBUG_MEMORY=1`, measure the longest step of the control and Bluetooth tasks.
- **Flash writes have their own executor** (`Worker`), so saves never hold up the stick.
- **Slint has a core and an executor of its own**, because it draws a frame in one go.
- **Bluetooth has its own executor**, one above `Control`. A write goes out at once, and never waits for the
  console, touch or a slow I2C bus. On `Control` it would need a larger stack there, also on remotes that only use
  ESP-NOW. The price is a stack of 10 KB that stays reserved after Bluetooth was used once.
- **No interrupt executors**: the stick curve needs floating point numbers, which are not safe in interrupts on this
  chip.

**The control path counts whole ticks of 1 ms**, not microseconds from the call. So packets keep an even distance,
and tests can compare the exact tick of each packet.

**Tasks are permanent.** They wait for a start signal. No start can fail for lack of memory, and the memory is not
cut into pieces by stacks that come and go.

**Layers only look down**, and decisions are plain functions in `pm-core`. Both keep most of the code testable on a
computer. `check_boundaries.py` checks the layers, so they do not wear off.

**The control crate does not know the update code** and the other way round: an update cannot touch the path from
the stick to the board.

## Memory

- **Small blocks internal, large ones in PSRAM.** Blocks up to 512 bytes go to internal RAM first, larger ones to
  PSRAM. 32 KB of internal RAM is kept back for DMA and the radio.
- **Atomics and locks never in PSRAM.** The atomic instruction of the ESP32-S3 (`s32c1i`) does not work there. So
  `Arc` is forbidden in our code, and small blocks that core 0 asks for may use the reserve, because the radio
  driver and Embassy put locks there. `heap::small_blocks_in_psram()` counts blocks that had to go to PSRAM after
  all. It must be 0, and the radio refuses to start if it is not.
- **The large blocks of a radio are kept when it stops** (`RADIO_BLOCKS` in `hal/src/esp/heap.rs`). Bluetooth needs
  blocks of 9.4 and 8.6 KB, Wi-Fi and ESP-NOW 7 and 4.6 KB. With time the free memory is in smaller pieces, and
  `esp-radio` stops the firmware if it does not get a block. That happened after two changes between Bluetooth and
  ESP-NOW, with 84 KB free. So a radio gets its large blocks before its driver starts, and without them the start
  fails with an error. The next start of any radio uses the same blocks. Nothing is reserved for a radio that was
  never used. For this, `esp-rtos` has the feature `alloc` in place of `esp-alloc`: its stacks would not come from
  our heap otherwise. The self-test starts each radio while the memory is split into pieces of 8 KB.
- **A second radio starts without a restart if it fits** (`comms_has_memory_for`). If not, the Boards page asks for a
  restart, and a pairing goes on after it.
- **TLSF as heap algorithm.** The default of `esp-alloc` walks a list of the free blocks with interrupts off. Slint
  and Lua keep thousands of small blocks.
- **Large async state on the heap.** An `async fn` holds everything it waits for, and polling copies it. The I2C
  future of 350 bytes cost 1.8 KB of stack in every layer above. `i2c::transfer` keeps it on the heap: 7 KB less
  stack at the start, 6 KB less in the charger code.
- **`stack_check.py` in each build.** It adds up the stack of the deepest calls of each task and stops the build if
  too little is left. Two stacks were too small before that, and nothing else shows it before a crash. It cannot
  follow calls through pointers, so the console command `stacks` shows the real use. Each thread
  also needs 1 KB for interrupts, which use the stack of the running thread.
- **32 KB instruction cache, 32 KB data cache with lines of 64 bytes.** 64 KB of data cache would take 32 KB from
  the heap.
- **Optimised for size** (`s`) with link-time optimisation. The chip crates use level 3: code that runs while the
  flash is busy must be inlined, or it would end up in flash. So do the crates that draw, on boards that run from
  PSRAM (`build.py`). From flash, the bigger code draws 1 to 3 % slower.
- **All fonts and pictures stay in flash.**

Stacks, with the deepest calls from the build and the rest measured by the self-test:

| Thread | Stack | Deepest calls | Never used, with 1 KB for interrupts |
| --- | ---: | ---: | --- |
| `system` | 12 KB | 8,304 | 7,024 of 13,312 |
| `worker` | 10 KB | 6,112 | 8,624 of 11,264 |
| `bluetooth` | 10 KB | 6,448 | 8,256 of 11,264 |
| `control` | 6 KB | 1,776 | 5,712 of 7,168 |
| `ui` | 32 KB | 18,144 | 18,960 of 33,792 |
| `main`, ends after the start | 8 KB | 4,848 | 5,600 of 9,216 |
| `update`, in PSRAM, only during an update | 64 KB | 19,088 | about 23,000 of 65,536, in a real update |

The self-test connects to nothing. The deepest calls of `system` need a Wi-Fi connection, those of `worker` a new game.

Before the radio starts, 119 KB of internal RAM are free. ESP-NOW and Wi-Fi take 36 KB, Bluetooth 48 KB, with their
threads. The image has 5.5 MB and leaves 24 % of its slot free.

## Start and PSRAM

- **PSRAM is tuned at each start.** Octal PSRAM at 80 MHz needs a delay that differs between boards and chips. The
  start tries 14 settings and takes one from the middle of those that work, as ESP-IDF does. A Pingumote takes
  setting 4 of 2 to 6.
- **A failed memory test means 40 MHz**, which needs no tuning. If the start hangs there, the watchdog restarts the
  remote, and the next start uses 40 MHz. The remote is slower then, but it runs.
- **120 MHz for PSRAM is experimental**, and only on boards with `psram_mhz = 120`, now those with the CowESP. Drawing
  takes 6 to 15 % less time. The right delay depends on the temperature of the chip, and the program runs from PSRAM,
  so a wrong read can crash the remote. That is why ESP-IDF calls it experimental too. Four things protect it:
  - The start tries each setting at 106 to 150 MHz, as ESP-IDF does. It takes the one with the most reserve, or stays
    at 80 MHz if none allows 20 °C more and less. A Pingumote takes setting 1, for 30 °C less to 50 °C more. The result
    is kept while the remote is off. The measurement disconnects USB for a moment.
  - A timer reads the temperature of the chip once a second. It goes back to 80 MHz outside of that range, or if the
    sensor does not answer for 10 s.
  - After a crash, the next start uses 80 MHz.
  - The memory test runs at 120 MHz. If it fails or hangs, the remote uses 80 MHz.
- **PSRAM of any maker is accepted**, if it keeps data. `esp-hal` alone only takes chips of AP.
- **The program code is copied to PSRAM** on boards with enough of it, because flash is slow: 55 to 57 FPS, not 34 to 36
  (measured with 0.9.18). The code keeps its addresses, so backtraces and update images do not change. If the copy is
  wrong, the code stays in flash. `esp-hal` has no such option for this chip, so `hal/src/esp/code_ram.rs` does it.
- **Constants stay in flash.** In PSRAM they gave 0.12 FPS for 3 MB. So a flash write still stops both caches, and
  code that runs meanwhile must be in internal RAM.
- **The bootloader's RAM joins the heap** after the start of the scheduler.
- **Panel, touch controller, UI and motion sensor start at the same time.** The splash screen is drawn while the
  panel starts. `Boot complete` comes after 1.50 s.
- **A touch controller that does not answer does not stop the start.** The FT3168 goes to sleep some seconds after the
  last touch and then often does not answer. On the Leafblaster it has no reset pin, so a restart can find it asleep.
  It is tried again every 100 ms. The C++ firmware crashed and restarted there.
- **After several crashes during the start, only the first core dump is kept.** The others would erase the flash
  each time and hide the cause.

## Control path and radio

- **A failed stick reading** keeps the last value for 200 ms, then the stick is neutral. One bad reading is no jolt,
  and a broken stick does not drive on.
- **A side of the stick without a range gives neutral.** A bad calibration can leave no way between dead zone and
  end. The division would give "not a number" or full speed.
- **Unchanged data is repeated only every 100 ms** while the link is up. That saves air time and battery. A change
  goes out within 20 ms. The board counts the remote as lost after 1 s, so several packets in a row may get lost.
  After a lost ESP-NOW frame the newest position goes out at once.
- **Only one ESP-NOW frame is on its way.** The next one waits until the driver is done with it, and then has the
  newest stick position. A frame that the board does not answer takes 30 ms, so with a weak link frames queued up and
  the stick lagged by almost half a second.
- **At most six Bluetooth writes wait.** A seventh fails, and the transmitter pauses 100 ms. So the board gets only
  a few old stick positions after a stall.
- **The settings of the radio are those of older firmware**: ESP-NOW in station mode, no power save, transmit power
  13 dBm (52), channels 1 to 14, no encryption, no long range mode. The calibration of the radio is kept in NVS, so
  both can use it.
- **The radio follows its temperature.** Once a second, `hal/src/esp/phy_track.rs` lets the radio library correct the
  frequency and the transmit power, as ESP-IDF does. `esp-radio` leaves this out, so a remote that gets warm would
  slowly drift away from the board.
- **Channel search**: the saved channel for 3 s after a loss, then the next one every 200 ms. A new channel is saved
  when the link is up, so the next start finds the board at once.
- **Changing the channel runs on `Control`**, so the stick is not read during the call. It never happens while
  connected.
- **A filter sits between the Bluetooth controller and `trouble-host` 0.8** (`hal/src/ble.rs`). Without it a peer
  can crash the remote: an empty packet or a request that is too short reads past the end. The filter drops such
  packets. It also stops endless questions after impossible answers, keeps the packet size (MTU) that boards are
  used to, and reports why a connection failed. When a board asks for other connection parameters, as a VESC Express
  does, the controller answers our reply with a connection handle that would also crash the stack. The filter removes
  it.
- **Bluetooth scans only when the old link has ended**, and sends only when the whole service of the board is found.
- **A flash write also holds back the radio interrupts.** It masks the interrupts of both cores, 45 ms for an erase
  as a rule, 400 ms at most. Received packets wait in the DMA buffers of the radio. `esp-hal` has no interrupts that
  run while the flash is busy. So saves are small and rare. For the same reason, blocked interrupts give a warning
  after 300 ms, and only the second time in a row a panic.

## Storage

- **Our own NVS** (`hal/src/nvs_flash`), as a copy of the behaviour of ESP-IDF, byte for byte. The crate `esp-nvs`
  is good, but writes and repairs in its own order. Tests could then only compare contents, not bytes.
- **A power loss during a save never loses a record.** NVS keeps larger records in two parts. After an unlucky power
  loss, ESP-IDF mistakes the old part for a copy of the new one and deletes both. Our search also compares the
  number of the part. The format and the order of writes are the same. The tests cut the power at every single flash
  operation.
- **Our own LittleFS** (`storage/src/littlefs`), without `unsafe`. The crate `littlefs-rust` failed the comparison
  with the C library: it leaves out the forward checksum, keeps pointers to freed memory after a failed write, and
  can loop for ever. Disk version 2.1, the same as before.
- **Saves run in the background on `Worker`.** Pairing data is copied, and two requests before the write become one.
  Sleep and restart wait up to 2 s for them.
- **A setting that this version does not know** becomes a harmless value when it is read. Otherwise one unknown
  value after a downgrade would block all saves.
- **The list of games reads 256 bytes of each game**, not the whole file. The list opens faster. A game with a
  damaged end shows in the list and fails when it starts.
- **A damaged file system gives an error**, not a restart. It is never formatted by itself.

## Wi-Fi and updates

- **TLS is `rustls`** with a crypto provider from the RustCrypto crates, and the trusted roots of Mozilla
  (`webpki-roots`). TLS 1.2 and 1.3. Host name and chain are always checked. Dates are not, because the remote has
  no clock.
- **TLS has a thread of its own** with 64 KB of stack in PSRAM and priority 1, below `Worker`. An update from GitHub
  used 41 KB, because one certificate needs P-384. Flash writes go to
  `Worker`, because their stack must be in internal RAM.
- **The network has two tasks.** `net_driver_task` moves packets, `net_task` serves the connection. In one task, a
  waiting read would wake itself for ever and leave `Worker` no time.
- **The TLS thread pauses for 1 ms before each long step**, so the watchdog (5 s) only sees the longest single step. The
  estimate for the longest one, a P-384 signature check, is 0.8 s. The image check pauses after every 64 KB.
- **The image is checked once**, before the slot is selected. A second check would read the same bytes again.
- **A redirect from HTTPS to HTTP is refused.**
- **A Wi-Fi start that fails half-way is undone**, and a stop that fails is remembered. `esp-radio` alone would take
  a half started driver for a good one. `hal/src/esp/wifi_core.rs` does it. The linker option `--wrap` leads the
  calls there, so `esp-radio` stays unchanged.
- **Received frames go to a queue of our own** (`wifi_sta.rs`) that is emptied before the driver frees its memory.
- **No WPA3-only and no "Enhanced Open" networks.** Espressif built the Wi-Fi libraries for Rust without these
  handshakes, and no setting changes that. Networks that allow WPA2 as well work. The ways out: a
  `libwpa_supplicant.a` built from ESP-IDF with `CONFIG_WPA3_SAE` and `CONFIG_OWE_STA`, which must fit the driver
  version of the crate, or a request to esp-rs.

## Bootloader

It stays the one of ESP-IDF 6.1.1, built from the unchanged source with the settings in `firmware/bootloader`. An
update over the air never replaces it, so the firmware must start from old ones anyway. It does so from those of
0.9.0, 0.9.18, 0.11.0 and 0.12.0. A new bootloader would not make anything faster: clocks, PSRAM and the code copy
belong to the application.

**What it lacks: going back by itself after a bad update** (`CONFIG_BOOTLOADER_APP_ROLLBACK_ENABLE`). Today a new
image counts as good at once, and if it cannot start, only USB helps. A new bootloader needs USB, or an application
that overwrites address 0 itself. If the power fails in that second, the remote only starts again after flashing
over USB.

## Display

[Rendering performance](render-performance.md) explains how a frame is drawn, and what was tried. In short:

- No frame buffer: lines go to small DMA buffers in internal RAM. Drawing into PSRAM was slower by almost half.
- The UI loop owns the panel, so there is no lock. Brightness and sleep are requests between two frames. If there
  are several, the last one counts.
- Touch has a task of its own on the other core. It does not wait for the end of a frame. Moves that pile up become
  one, a press or a release never gets lost.
- A new screen rotation applies at once. A finger that is down during the change presses nothing. On a panel that is not
  square, the pages are laid out again for the turned size.
- The panel starts or the remote restarts. A dark display that seems to work would be worse.

## Games

**Lua is the original C code** (5.5.0, 32-bit numbers), not a Rust interpreter. Those that exist use 64-bit numbers,
so the results of installed games would change. None counts memory in the same way, so the limit of 256 KB would
mean something else. A translation of 20,000 lines of C would be `unsafe` all over.

- `lua/src/vm.rs` is a small safe interface. Lua reports errors with `longjmp`, which must not jump over Rust
  functions. So a Rust function returns its failure, and the C part (`lua/c/shim.c`) raises the error.
- The C library functions that Lua needs are written in Rust, and are the same on the computer and on the remote.
- A game that runs out of memory stops with an error. The firmware goes on.

- **A script cannot fill the stack.** Lua allows 200 nested calls from C functions such as `string.gsub`. They need up
  to 170 KB, but the thread has 32 KB, and the remote would crash. Now such a script stops with `C stack overflow`
  while 13 KB are still free. A search pattern may have 100 parts instead of 200. The supplied games use 5 KB.

## Power

- **500 ms hold to start.** The low-power coprocessor (ULP) watches the button from the moment of the wake, before the
  bootloader has finished. So the hold is measured right, and a short tap leaves the display dark.
- **The chip is slowed down before deep sleep.** The delay of the PSRAM tuning only fits one clock. `sleep.rs` stops
  core 1 and takes flash and PSRAM to 20 MHz first. If the chip does not sleep within 1 s, it restarts.
- **An empty battery turns the remote off.** A board with the SY6970 cuts the battery off at the first reading below
  3.0 V. The others turn off after 5 s and five low readings in a row, as with the power button. One good reading or
  USB power starts the count again. A reading below 2.0 V is a failed one. **While somebody rides, the remote only
  beeps.**
- **The auto-off timer is a deadline.** An input moves it, and wakes nobody.
- **A hanging small task restarts the remote** after 5 s. Power management shares its executor, so holding the
  button for 10 s could not help then.

## Console, log and crash reports

- **The log must never hold up a task.** Lines go to a buffer, and lines that do not fit are dropped and counted.
  If a computer takes nothing for 1 s, output is dropped until it reads again. 50 ms, as in ESP-IDF, was too short: a busy
  computer sometimes lost the answer to a command. Without a computer nothing waits.
- **The console only runs while a computer is connected**, and starts after the splash screen.
- **Commands run one after the other.** The reply waits for older log lines, so they cannot mix.
- **A core dump has registers and stacks, no heap.** The partition has 64 KB, a dump about 18 KB. The format is that
  of ESP-IDF, so `esp-coredump` and the web tool read it. An async task shows as its executor.
- **The report of a full stack names the thread.** Often only the scheduler finds it, at the next change of thread.
  Its message has nothing but addresses, and its own backtrace does not help. So the report shows the name and the
  backtrace of the thread. If one stack alone is too large for the core dump, the dump keeps the newest part.
- **The settings schema is in the firmware.** The web tool asks for names, limits and choices, so it fits each
  version. See [Settings console](settings-console.md).
- **`SOURCE_DATE_EPOCH` fixes the build date**, which is in UTC. The same source then gives the same image.

## Tests

- **`pm-hal` has a version for the computer**, so tests and simulator run the real code of all other crates.
- **Recorded data is the reference** for packets, stick values, NVS, LittleFS and the charger registers. The files in
  `firmware/tests/golden` come from the firmware up to 0.12 and from the libraries of ESP-IDF. The button part of
  `input/inputs.txt` was recorded again when the double click no longer waited for a third press.
- **The same bits**, not nearly the same: the stick curve uses its own `powf` and `fmaf`, so a computer and the
  remote give equal results. See [Testing](testing.md).

## Optimisations and what they gave

| Optimisation | Effect | Measured with |
| --- | --- | --- |
| Code in PSRAM | 34 to 36 -> 55 to 57 FPS on the statistics page | 0.9.18 |
| Pages slide from two pictures in PSRAM | 22 -> 48 to 52 FPS while sliding | 0.11.7 |
| Each pixel of a slide is written once | 2 ms less per frame | 0.13.0 |
| Slint 1.20 | full redraws 7 to 18 % faster | 0.12.0 |
| Cache for text layout, in the Slint fork | +4.8 % FPS while scrolling the menu | 0.10.4 |
| Text masks, palettes, corner tables, direct bitmap lines, in the Slint fork | menu from 39 to 49 FPS, with all of these and the next row | 0.10.4 |
| Pause after a slow frame only if nothing else ran | +4.8 % FPS while scrolling | 0.10.4 |
| Arcs skip their empty centre | 27.2 -> 30.9 FPS on the statistics page | 0.9.15, code in flash |
| Lists of visible items and covers are reused from line to line | +1.5 and +0.7 FPS | 0.9.15, code in flash |
| Narrow areas fill the whole DMA buffer | 18 -> 6 transfers per frame, +4.8 % FPS | 0.9.15 |
| One DMA buffer for each changed area | 93 -> 14 to 20 transfers per frame | 0.9.2 |
| A transfer starts as soon as the bus is free | 0.4 ms less waiting, +1 FPS | 0.9.18 |
| Pixels are drawn in the byte order of the panel | no swap of 3.9 ms for a full frame | 0.9.2 |
| No time stamp for each line | 0.8 ms less per frame | 0.9.2 |
| Level 3 for the crates that draw | menu from 62.3 to 63.5 FPS, riding from 84.8 to 86.9 FPS at most, for 370 KB | 0.13.3 |
| I2C future on the heap | 7 KB less stack at the start | 0.13.0 |
| Font tables as constants in flash | 48 KB of internal RAM | 0.10.1 |
| Async tasks in place of threads | 88 KB of internal RAM free on the menu (without two threads of the radio, 16 KB), before 25 to 33 KB | 0.13.0 |
| List of games reads 256 bytes of each | not measured | |
| A colour of the colour slider is computed once per column | not measured | |

The rows up to 0.12.0 were measured with the renderer of the older firmware, which was written in C++ and had the
same design. Do not add them up: each has another starting point. The original reports are in
`docs/render-performance.md` at tag `v0.12.1`.

## Differences to firmware 0.12

For users and developers who know the firmware up to 0.12, which was written in C++. Packets, settings, games, the web
tool and the pages are the same. An update over the air works in both directions, see [OTA updates](ota.md).

| Difference | Reason |
| --- | --- |
| **Wi-Fi networks that only allow WPA3, or "Enhanced Open", cannot be used.** Only updates need Wi-Fi | [Wi-Fi libraries](#wi-fi-and-updates) |
| **A new screen rotation shows at once**, and 90° and 270° fit on the 410 x 502 board | It needed a restart |
| **An empty battery turns off all boards**, not only those with the SY6970 | They beeped until the protection of the battery cut off |
| **A stick side without a range gives neutral** | It sent "not a number" or full speed |
| **A power loss during a save never loses boards or calibration** | Error in the NVS of ESP-IDF |
| Update and Wi-Fi pages, "Cancel" and switching off react at once | Tasks no longer look at flags every 100 to 200 ms |
| Deleting or choosing a board does not wait for the flash | Saves run in the background |
| The motion page shows the reading of the firmware, not one of its own | The page could swallow a tap |
| **An unchanged stick is sent every 100 ms over ESP-NOW**, not every 500 ms | The board counts the remote as lost after 1 s, so two lost packets were enough |
| **Holding the button for 10 s does not turn the remote off during a ride**, as long as telemetry arrives | The button is also a control |
| Holding the button for 10 s does not help if a small task hangs. The watchdog restarts the remote after 5 s | They share an executor |
| An update refuses redirects from HTTPS to HTTP, old encryption, and certificates with only a "common name" | Rules of `rustls` |
| Names with invalid characters show a replacement character | Rust texts are always valid UTF-8 |
| Numbers in a game can differ in the last binary digit | Another library for mathematical functions |
| Colours of the theme slider can differ by 1 of 255 | Computed once per column |
| A log line can be missing after a flood of lines. The number of lost lines is shown | [The log](#console-log-and-crash-reports) |
| Log lines of ESP-IDF parts (NVS, LittleFS, network) are gone. After a low supply voltage only the next start reports it | These parts no longer exist |
| A core dump has stacks only | The old dump did not fit into its partition |
| The build date in `version` is in UTC | Repeatable builds |
| Damaged Bluetooth packets get no answer | [The filter](#control-path-and-radio) drops them |
| A build also makes a `.merged.bin` on request, and there is a self-test image | [Hardware tests](hardware-tests.md) |
