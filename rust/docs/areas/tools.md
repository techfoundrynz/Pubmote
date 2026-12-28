# Simulator, comparison and build checks

## Pictures: C++ project's simulator against the Rust UI

`python rust/tests/tools/compare_ui.py --output <directory>` draws 36 screens and states at 240x240, 466x466 and 410x502 with
both, and writes a table and an HTML report. The data is the same fixed example data on both sides, so this checks the
UI and its drawing. It does **not** check which values the firmware puts on the screen.

Result with the same font files on both sides (108 pictures, 2026-12-29):

| Panel | Pictures that are equal | Others |
| --- | ---: | --- |
| 240x240 | 36 of 36 | |
| 466x466 | 10 of 36 | 26 pictures: the same 3 pixels at the tip of the "back" arrow, up to 77 of 255 |
| 410x502 | 10 of 36 | 26 pictures: 3 pixels at the tip of the "back" arrow |

"Equal" allows 2 of 255 for each colour. The reason for the arrow pixels is not known. They are in a letter of the icon font, and all
pictures without the arrow are equal.

With the firmware's own bitmap fonts (`--device-fonts`), 0.5 to 17 % of the pixels differ from the old simulator:

- Letters have whole-pixel widths and other soft edges. Texts, and controls that take their size from a text, move by one or two
  pixels.
- `wifi` differs most. The example text there has a bullet (U+2022), and `stats` has a degree sign. The bitmap fonts do not have these
  characters and show a gap, which is wider than the bullet in the old picture, so the list grows. The firmware
  never writes these two characters: only the old simulator's example data does.
- The C++ firmware has the same bitmap fonts: `test_fonts.py` compares the lists of sizes and characters, and both use the same `.slint` files and
  the same Slint version. So the device should look like the Rust pictures. Nobody has compared photos or a screen dump of a device.

## The simulator

`python rust/simulator/simulator.py run` starts the whole firmware on the computer and opens the two windows of the old simulator.
The old simulator showed the UI with stand-ins for everything behind it. The new one runs `app_main`, all tasks, the settings, the
radio protocol and the Lua games. Only the hardware is simulated:

| Part | Model |
| --- | --- |
| Touch, charger, motion sensor, vibration | The registers of each chip on the I2C bus (`devices.rs`) |
| Panel | The picture memory of the panel, filled by the real display commands |
| Stick, button, interrupt lines | Levels on the pins. "Up" and "right" are the same on every board |
| Board | The receiver script `vesc_express/pubmote.lisp`, with pairing, telemetry, and silence when it is out of range (`receiver.rs`) |
| Flash | Settings and games, kept in the directory given with `--state` |
| Deep sleep and restart | The program of the remote ends and starts again. In the window, Enter or "Charging" wakes it |

- Panel sizes: `--width` and `--height` pick the board. Only 240x240, 466x466 and 410x502 exist, because the firmware is built for a board.
- The first start is a calibrated remote that is paired with the simulated board and has the games of `fs/games`. `--new` starts a remote from the factory.
- Enter is the button of the remote, held as long as the key. Holding it switches the remote off, but only when both footpads are off:
  the firmware ignores a long press while the board runs.
- `--script <file>` runs without windows. The commands are listed in `simulator/src/commands.rs`. Example:

      wait 2500
      stick 0 1
      wait 250
      status
      screen menu
      wait 500
      screenshot menu.png

- `--console` connects the terminal to the USB console of the firmware. In a script, `console settings` sends a line to it.
- `capture` writes the pictures of all screens with fixed example data, as before.

The remote and its window are two programs that talk over a local connection. Slint has one event loop for each program, and the firmware needs its own.

What is missing, and why:

- **Browser version**: still the old UI-only one (`web-build` calls `scripts/simulator.py`). The firmware needs threads and its own event loop, and a second
  set of host functions for the browser would have to be written.
- **Bluetooth boards**: the simulated board speaks ESP-NOW only. The host version of `pm-hal` has no radio partner for Bluetooth that a program can use on the real clock.
- **Wi-Fi and updates**: the pages open, but there is no simulated access point or update server.
- **Other panel sizes** than those of the boards.
- **Timing**: Windows wakes a sleeping thread only every 1 to 16 ms. So the simulator says nothing about speed or about the timing of the control path. The tests with the manual clock do that.
- The vibration, sound, LED and brightness are not shown. The log names them.

## Bugs in the C++ project that this work found

The port keeps the behaviour of the firmware. None of these is fixed.

- `buzzer.c` keeps the last frequency of one timer in two places, so after a switch between the two ways to make a sound the
  timer can keep the wrong frequency.
- `remoteinputs.c`: after a failed ADC read the stick keeps its last value. This is the control path, so the user decides.
- Pairing keeps only the low byte of the receiver's API version. Pairing codes above 2^31 are printed as negative numbers.
- The input calibration task reads the state of the UI from another task.
- GPIO detection leaves out pins 0 and 3, which some boards could use.
- `wifi_screen.cpp:365` shows "8-63 password bytes" with an en dash (U+2013) that the bitmap fonts do not have: a gap appears.
- `docs/simulator.md` says that the keypad letters change within 800 ms. The code uses 1 s.
- `tests/dma` does not compile, and `tests/test_stats_dimming.py` fails, because the sources have changed since. No CI job runs them.

## Atomics and PSRAM

The atomic instruction of the ESP32-S3 (`s32c1i`) does not work in PSRAM. `check_boundaries.py` refuses `alloc::sync` and boxed
types with atomics in our own device code. Other crates still have some:

| Crate | What | In PSRAM? |
| --- | --- | --- |
| i-slint-core, vtable | Counters of `SharedVector`, `SharedString`, `VRc`. They use `portable_atomic`, which uses the same instruction here, also with its `critical-section` feature | Yes: every window, component and pixel buffer above 512 bytes. Small ones when less than 32 KB of internal RAM is free |
| esp-radio-rtos-driver | The lock in each queue, semaphore and timer list of the radio driver | Only when less than 32 KB of internal RAM is free |
| rustls | Settings and a few small objects | `pm-net` checks the address of its settings. The others: only when internal RAM is low |
| futures-intrusive, cordyceps, embassy-sync, lock_api, bytemuck, stable_deref_trait, pin-weak, taffy, primeorder | Tests, `std` only, or features that nobody uses | No |

The C++ firmware has the same instruction on the same Slint counters and runs. So the effect is less than a crash, but nobody knows what it is.
Only a test on a device can tell.
