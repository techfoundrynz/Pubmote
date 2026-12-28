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
  without them, and no setting changes that. A network that allows only WPA3 does not work any more for updates and
  games. Networks that allow WPA2 as well still work. The reason and a way out are in [areas/net.md](areas/net.md).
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
