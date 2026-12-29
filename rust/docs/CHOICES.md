# Why bare-metal esp-hal and not esp-idf-svc

Two ways exist to write ESP32-S3 firmware in Rust:

- **esp-idf-svc**: Rust on top of ESP-IDF. FreeRTOS, drivers, NVS, TLS and Bluetooth stay C code.
- **esp-hal**: bare-metal Rust. No ESP-IDF and no FreeRTOS. Only the radio libraries stay C, because
  Espressif gives them out as binaries only.

The user chose esp-hal: "go straight esp-hal". This page holds the facts around that decision. They come
from the sources of the crate versions the port uses: esp-hal 1.3.0, esp-rtos 0.5.0, esp-radio 1.0.0-rc.0,
esp-alloc 0.12.0.

## What speaks for esp-hal

- Espressif pays developers for esp-hal. The readme of the `esp-idf-*` crates says that they "are a
  community effort" and that Espressif puts "little to no paid developer time in these".
- The C++ firmware uses ESP-IDF 6.1. The changelog of esp-idf-sys names only "basic compatibility" with
  6.0. A first step to esp-idf-svc would have meant to go back to an older ESP-IDF or to patch the crate.
- With esp-idf-svc, most of the C code would stay. The result would be a Rust shell around C, not a port.
- The user's Slint fork runs without `std`.
- The build needs Cargo and the Xtensa toolchain. It does not need PlatformIO, CMake or the ESP-IDF
  component manager.
- The C++ firmware runs its code from PSRAM on four of the five boards. That matters: it measured 34 to 36
  FPS from flash and 55 to 57 FPS from PSRAM. The option of esp-hal 1.3.0 for this (`code-in-psram`) does not
  support the ESP32-S3. The port has its own version, `crates/hal/src/esp/code_ram.rs`.

## What it costs

ESP-IDF gives these for free. The port has to bring its own version, and each one must read and write the
same data as before:

- NVS in the format of ESP-IDF, LittleFS, OTA slot selection and image checks.
- Core dumps in the partition that `firmware_tool` reads.
- The settings console, with the text output that `firmware_tool` parses.
- TLS and the HTTP client, and the network stack.
- The Bluetooth host, in place of NimBLE.
- Task watchdog, panic output, and log lines in the ESP-IDF format.

## Known limits of the crates

- **Release candidate.** esp-radio is 1.0.0-rc.0. Its Wi-Fi and Bluetooth parts need the `unstable`
  feature, so an update can break the build. The version is pinned with `=`.
- **Unstable drivers.** In esp-hal 1.3.0 only GPIO, UART, I2C master, SPI master and the random number
  generator are stable. The firmware also uses ADC, LEDC, RMT, USB Serial/JTAG, DMA, PSRAM, sleep and
  flash, which are marked unstable. LEDC (buzzer) is marked for a rewrite with breaking changes.
- **No WPA3 and no OWE.** The C++ firmware has both switched on. The Wi-Fi libraries that esp-radio uses are built
  without them, and no setting changes that. A network that allows only WPA3 does not work any more for
  updates. Networks that allow WPA2 as well still work. The reason and a way out are in [areas/net.md](areas/net.md).
- **Wi-Fi memory.** The esp-radio documentation gives 47 to 57 KB of heap for a station with the default
  settings. The C++ firmware uses smaller buffer counts to fit. The port has to set them too.
- **Atomics in PSRAM.** The ESP32-S3 instruction for atomics does not work on PSRAM. ESP-IDF has a workaround
  switched on. In the port, atomics, locks and scheduler objects must be in internal RAM.
- **Two cores and flash writes.** A flash write switches the cache off. esp-storage parks the other core
  for that time (`multicore_auto_park`), or returns an error. The C++ firmware goes through ESP-IDF, which
  keeps interrupts in IRAM running. The port must show that a settings write does not disturb the control
  packets.
- **Toolchain.** Rust for Xtensa is not part of the official Rust release. It comes from Espressif's fork
  (`espup`, or a release of `esp-rs/rust-build`), and `core` and `alloc` are built from source with an
  unstable Cargo option.
- **Host tests use a different Rust.** They run with the normal stable toolchain on x86-64. They cannot
  find errors in the hardware layer, in timing or in stack use. Only a device can.

## Why async tasks (Embassy) and not threads

The first version of the port copied each FreeRTOS task as a thread. The user then decided that the port is
also a re-architecture and that it uses Embassy "wherever a new project would".

What speaks for it:

- **Memory.** The stacks of the permanent C++ tasks take 61 KB of internal RAM with the console running, 32 KB of
  it for the user interface. Bluetooth adds 4 KB. Internal RAM is what the remote runs out of first. Async tasks
  share the stack of their executor.
- **No waste of time.** A task waits for an event and is woken by it. Several C++ tasks wake up 10 to 100 times
  per second only to look at a flag.
- **Drivers.** esp-hal, the network stack (`embassy-net`) and the Bluetooth host (`trouble-host`) are made for it.
- **Tests.** All tasks run on one thread with a clock that the test controls. Tests of timeouts are exact and
  need no real waiting.

What it costs:

- A task that does not reach its next `.await` holds up all others on its executor. FreeRTOS would switch away.
  That is why flash writes have their own executor, and why there is a time limit for one step.
- Two tasks with the same priority took turns every millisecond in FreeRTOS. On one executor they run one after
  the other. The order is now fixed, which is easier to test, but it is a difference. The control path tests
  compare the send times with the C code.
- A cancelled wait can lose data if the code is careless. The rules in [ARCHITECTURE.md](ARCHITECTURE.md) and the
  reviews look for that.
- The Slint event loop draws a frame in one go, for up to 16 ms and more. It has a core and an executor of its own.

Interrupt executors would let the control path interrupt everything else. They are not used: the stick curve
needs floating point numbers, and those are not safe in interrupts on this chip.

## Decisions inside the port

- One crate, `pm-hal`, touches the hardware. It has a device and a host version with the same functions,
  so the tests and the simulator run the real application code.
- The code is split into layers that only use lower layers. See [ARCHITECTURE.md](ARCHITECTURE.md). The C++
  names stay in comments and in the feature list, so a reader can still compare both.
- The user interface files (`.slint`) are the ones of the C++ firmware, unchanged and not copied.
- Delays on the control path count FreeRTOS ticks, not microseconds, so packets leave at the same times.

What each area does differently, and why, is in `docs/areas/`.

## What differs from the C++ firmware

Every difference that is on purpose. Everything else is meant to be the same, and [FEATURES.md](FEATURES.md) lists it.
The bugs of the C++ firmware have [their own page](CPP_BUGS.md). Only the row about the stick changes what the board receives, and only for a
calibration of no use. None changes the format of the packets or the time after which the remote sees a lost connection.

### You can notice it

| Difference | Reason |
| --- | --- |
| **A Wi-Fi network that allows only WPA3, or an open one with encryption ("Enhanced Open"), cannot be used.** Networks with WPA2, or with WPA2 and WPA3, can. The board link does not use Wi-Fi networks, so only updates are affected | Espressif built the Wi-Fi libraries for Rust without them. [areas/net.md](areas/net.md) has a way out |
| **A new screen rotation shows at once**, not after a restart. On the 410 x 502 board, 90° and 270° fit the panel | Bug in C++, fixed as decided. [areas/display.md](areas/display.md#screen-rotation) |
| **An empty battery turns off the boards without the SY6970** after 5 s, but not during a ride | Bug in C++, fixed as decided. [areas/power.md](areas/power.md#an-empty-battery) |
| The Update and Wi-Fi pages, "Cancel" and switching off react at once, not after up to 200 ms | Tasks wait for an event and do not look at a flag again and again |
| Deleting or choosing a board does not wait until it is saved | The save runs in the background. Sleep and restart wait for it |
| After new paired boards from the web tool, the answer comes before the remote has connected again | The radio is switched by one task only, so that this cannot collide with Wi-Fi |
| The IMU page shows the last reading of the firmware, not one of its own | In C++ two tasks read the sensor, and the page could swallow a tap |
| A game file with a damaged end is in the list, and fails when it starts | The list reads only the first 256 bytes of each game, so it opens faster |
| The numbers in a game can differ in the last digit (binary) | Mathematical functions come from another library |
| Invalid characters in names and texts show as a replacement character | Rust texts are always valid UTF-8 |
| After going back from a newer firmware, a setting that this version does not know gets a harmless value | C++ used the unknown number, and could then no longer save the settings |
| Colours of the slider for the theme can differ by 1 of 255 | Each column is computed once, which is faster |
| The build date in `version` is in UTC | Two builds of the same source give the same file |
| Some lines are missing in the log: those of ESP-IDF parts that no longer exist (NVS, LittleFS, network), and "Console waiting for memory" | The parts are new, and the console needs no memory at its start |
| A build also gives a `.merged.bin` for address 0, and there is an image for the self-test | For the first flash and for tests of the hardware |

### Only in failures

| Difference | Reason |
| --- | --- |
| **A side of the stick without a range after a bad calibration gives neutral.** C++ sends "not a number", full speed or the wrong direction | Bug in C++, fixed as decided. [areas/input.md](areas/input.md#a-calibration-without-a-range) |
| **A power loss during a save never loses paired boards or the calibration** | Bug in ESP-IDF, fixed as decided. [areas/store.md](areas/store.md#power-loss-during-a-save) |
| **A task that hangs is ended by a restart** after 5 s at most. C++ ended the stick task and the task of the motion sensor after 1 s while switching off | An async task cannot be ended from outside |
| **If one of the small tasks hangs, holding the power button for 10 s does not switch the remote off.** The watchdog restarts it after 5 s | Power management shares its executor with these tasks |
| **Interrupts blocked for 300 ms** give a warning, and a second time in a row a restart. After 3 s the hardware restarts the remote. C++ restarts after 300 ms (FEATURES 30.4) | A slow erase of the flash blocks interrupts for up to 400 ms |
| The console has no answer "Out of memory". The remote restarts (FEATURES 6.10) | Rust ends the program when a small block of memory is not available. The largest answer is far below the free memory |
| A core dump has registers and stacks, but no other memory. Async tasks show as their executor (FEATURES 30.2) | The dump of the C++ firmware does not fit into its partition |
| If several starts in a row crash, the core dump of the first one is kept | Each crash would erase the flash again and lose the first cause |
| With a supply voltage that is too low, the line "Brownout detector was triggered" is missing. The next start still reports the reason | The hardware restarts the chip directly |
| If the converter for stick and battery does not answer, the remote restarts after 250 ms, not after 300 ms | It has its own time limit. In C++ the interrupt watchdog does it |
| PSRAM that fails its test at 80 MHz, or stops the start there, runs at 40 MHz | C++ restarts again and again |
| A scan for networks that never ends fails after 20 s | C++ waited for ever |
| An address from the network that arrives after "Cancel" is ignored | Bug in C++ |
| An update refuses a redirect from HTTPS to HTTP, certificates that only have the old "common name", wildcards for a whole ending such as `*.com`, and servers that know only old encryption. The trusted issuers are those of Mozilla | Rules of the TLS library |
| Log and console output is dropped when its buffer is full, or when the computer takes nothing for 50 ms. The number of lost lines is shown | The log must never hold up the control tasks |
| A display driver that cannot start restarts the remote | In C++ the remote ran on with a dark display |
| A damaged file system that stops the C++ firmware gives an error, and the games are not available | A restart would not help |
| A restart from the console or after an update waits up to 2 s for saves, and so does sleep | Saves run in the background |
| If the chip does not go to sleep within 1 s, it restarts, also in the first steps of the start | As ESP-IDF does, but written again |
| Damaged Bluetooth packets are dropped without an answer. C++ answers "not supported" | They would crash the Bluetooth library, so a filter in front of it removes them |
| A game that runs out of memory while the firmware looks for one of its functions stops with an error | C++ restarted the remote |
| After a restart, the first line of the ROM can name another reason (`rst:0x3`, before `rst:0xc`). The USB port may disappear for a moment | The chip is reset with its USB part. Seen on a Pingumote |

### Internal, and speed

| Difference | Reason |
| --- | --- |
| Async tasks on five executors (the fifth only once Bluetooth is used), not FreeRTOS tasks with a stack each | Less internal RAM, see above |
| **A write to the flash also holds back the interrupts of the radio**, for 45 ms typically. C++ only holds back the tasks. The control packets stop for that time in both | `esp-hal` has no interrupts that run while the flash is busy. Has to be measured, see [HARDWARE_TESTS.md](HARDWARE_TESTS.md) |
| Settings are written by the task `Worker` | A flash write must not hold up the control tasks |
| Touch has its own task and no longer waits for the end of a frame | Faster reaction |
| No lock around the display. If the brightness changes several times during a frame, the last value counts | One task owns the display |
| A Bluetooth scan starts only when the old connection has ended, and sending starts when all parts of the service are found, a moment later than in C++ | Rules of the Bluetooth library |
| The stack of 10 KB for Bluetooth stays reserved after Bluetooth was used once. C++ used 4 KB and gave it back | An executor cannot end. Remotes that only use ESP-NOW never reserve it |
| The stick is not read while the radio changes its channel. This never happens while connected | Both run on `Control` |
| Small blocks of memory for core 0 may use the reserve of internal RAM | Some counters of the radio driver do not work in PSRAM |
| TLS runs on its own thread with 32 KB in PSRAM. C++ used 8 KB of internal RAM. TLS 1.3 is possible, C++ has only 1.2 | The Rust library needs a larger stack |
| Memory for Wi-Fi frames on their way out is taken when needed, 16 at most. C++ always holds 8 | The Rust driver has no setting for it |
| The Wi-Fi driver does not save its settings in NVS a second time | They are in the settings of the firmware |
| The image of an update is checked once, C++ checks it twice | The second check read the same bytes again |
| The LED strip uses three memory blocks of its hardware, C++ one | No interrupt in the middle of a frame |
| The auto-off timer notes a time and is not restarted for each input | The same result with less work |
| NVS, LittleFS, JSON, Bluetooth, TLS and the core dump are new code. The formats are the same | No ESP-IDF |
