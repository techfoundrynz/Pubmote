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
- esp-hal 1.3.0 can run code from PSRAM (`code-in-psram`), like the C++ firmware does on four of its five
  boards. That matters: the C++ firmware measured 34 to 36 FPS from flash and 55 to 57 FPS from PSRAM.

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
- **No WPA3.** The esp-radio documentation says that WPA3 is not supported. The C++ firmware has it switched on
  (`CONFIG_ESP_WIFI_ENABLE_WPA3_SAE=y`). A network that allows only WPA3 would then not work any more for
  updates and games. Try this on a device.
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

## Decisions inside the port

- One crate, `pm-hal`, touches the hardware. It has a device and a host version with the same functions,
  so the tests and the simulator run the real application code.
- The application keeps the file layout and function names of the C++ firmware. A reader can compare both
  side by side, and the feature list points into both.
- The user interface files (`.slint`) are the ones of the C++ firmware, unchanged and not copied.

What each area does differently, and why, is in `docs/areas/`.
