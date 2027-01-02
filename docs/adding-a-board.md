# Adding a board

A board is one file: `firmware/boards/<board>.toml`. There is no other list. The build, the tests, the simulator, the
workflows and the release all read that folder. You only write code if the board has a chip that no other board has.

1. [Check the hardware](#1-check-the-hardware)
2. [Write the board file](#2-write-the-board-file)
3. [Test on the computer](#3-test-on-the-computer)
4. [Test on the remote](#4-test-on-the-remote)
5. [Release it](#5-release-it)
6. [Add a driver for a new chip](#6-add-a-driver-for-a-new-chip) (only if needed)

[Development](development.md) says which tools you need and how to flash and read the log.

## 1. Check the hardware

The board must have:

- An **ESP32-S3 with 16 MB of flash**. The partition table is made for this size.
- **PSRAM: 8 MB (octal) is recommended.** 2 MB (quad) works too, but pages change more slowly, because the program then runs
  from the flash.
- A **power button on GPIO 0 to 21**. Only these pins can wake the chip from deep sleep.
- **A stick on GPIO 1 to 20.** Pins 1 to 10 are the better choice (ADC1).
- A **battery that the firmware can measure**: a supported charger chip, or a voltage divider on GPIO 1 to 10 that keeps
  the pin below 3.1 V.
- A panel from this table. All other chips are optional.

| Part | Supported chips | Bus | Driver |
| --- | --- | --- | --- |
| Panel | GC9A01 (LCD) | SPI | `firmware/crates/drivers/src/gc9a01.rs` |
| Panel | SH8601, CO5300 (AMOLED) | QSPI | `firmware/crates/drivers/src/sh8601.rs` |
| Touch | CST816S | I2C 0x15 | `firmware/crates/drivers/src/cst816s.rs` |
| Touch | FT3168 (and FT5x06) | I2C 0x38 | `firmware/crates/drivers/src/ft5x06.rs` |
| Touch | CST9217 | I2C 0x5A | `firmware/crates/drivers/src/cst9217.rs` |
| Charger | SY6970 | I2C 0x6A | `firmware/crates/drivers/src/sy6970.rs` |
| Charger | AXP2101 | I2C 0x34 | `firmware/crates/drivers/src/axp2101.rs` |
| Battery without charger chip | voltage divider | ADC | `firmware/crates/services/src/charge/adc.rs` |
| Motion sensor | QMI8658 | I2C 0x6A or 0x6B | `firmware/crates/drivers/src/qmi8658.rs` |
| Vibration | DRV2605 | I2C 0x5A | `firmware/crates/drivers/src/drv2605.rs` |
| Sound | passive buzzer | PWM | `firmware/crates/services/src/buzzer.rs` |
| Light | WS2812 LEDs | one pin | `firmware/crates/services/src/led.rs` |

All I2C chips share one bus, so two chips with the same address do not work together. The build checks that.

These pins are never free: 22 to 25 (they do not exist), 26 to 32 (flash), 33 to 37 with octal PSRAM, 19 and 20 with a USB
console, 43 and 44 with a UART console. The build checks that too.

## 2. Write the board file

If the hardware already has a file in `firmware/boards/base`, such as the CowESP, [extend it](#extend-a-base). Otherwise copy
the file of the most similar board and change it. The name of the file is the name of the board. Use
`<maker or name>_esp32s3_touch_<panel size>`, with lower case letters, digits and `_`. **The name can never change later**:
remotes, the update server and the web installer find their firmware with it. No name may be the start of another name
followed by `-`.

Here is a file with every entry. Leave out what the board does not have: a whole section, or a single entry that is marked
"optional". An entry with a wrong name, a missing one, or a pin that cannot work stops the build with a message.

```toml
description = "Example, round 1.43 inch AMOLED"
release = false          # true: part of releases and nightly builds, see step 5

[module]                 # How the ESP32-S3 module is made. Look at its part number and data sheet.
flash = "qio"            # "qio" is faster and needs all four data lines. "dio" always works
psram = "octal"          # "octal" for modules with R8 in the name, "quad" for R2
psram_mhz = 80           # Optional. 120 is experimental and only for octal PSRAM, see design-choices.md
code_in_psram = true     # Runs the program from PSRAM. true with octal PSRAM, false with quad PSRAM
console = "usb"          # "usb": the USB port of the chip. "uart": a USB-to-serial chip at GPIO 43 and 44

[i2c]                    # The bus of touch, charger, motion sensor and vibration
sda = 47
scl = 48

[display]
driver = "co5300"        # "gc9a01", "sh8601" or "co5300"
shape = "round"          # "round" or "square": also a rectangle is "square"
width = 466              # Visible pixels
height = 466
x_gap = 6                # Optional. First visible column and row in the memory of the panel. A wrong value shows as
y_gap = 0                # a stripe of random colours at an edge
clock = 10
select = 9
reset = 21               # Optional
te = 41                  # Optional. TE of the panel: it marks the start of a new picture. Only used with a framebuffer
framebuffer = false      # Optional. Draws whole pictures in PSRAM first. Only for chips with fast PSRAM
data = [11, 12, 13, 14]  # AMOLED only: SDIO0 to SDIO3
# mosi = 11              # LCD only, in place of `data`
# dc = 8                 # LCD only
backlight = 42           # Optional. LCD: dims the light. AMOLED: turns the power of the panel on
backlight_on_level = 1   # Optional. 0 if a low level turns the light on

[touch]
driver = "ft3168"        # "cst816s", "ft3168" or "cst9217"
interrupt = 4            # Optional
reset = 5                # Optional

[power]
driver = "sy6970"        # "sy6970", "axp2101", or "adc" without a charger chip
interrupt = 6            # Optional. INT of the charger
battery = 1              # With "adc": the GPIO of the voltage divider. It is a GPIO, not an ADC channel
battery_divider = 3      # With "adc": battery voltage divided by the voltage at the pin
input_detection = true   # Optional, SY6970: false if D+ and D- of the charger are not connected
ir_compensation_mohm = 80     # Optional, SY6970: resistance between charger and battery. 0 if nobody measured it
ir_compensation_max_mv = 128  # Optional, SY6970

[input]                  # The pins of a new remote. The user can change them in the settings
button = 16              # Optional, but the remote cannot turn on without one
button_level = 0         # Optional. Level of a pressed button
joystick_x = 2           # Optional
joystick_y = 3           # Optional
invert_x = false         # Optional
invert_y = false         # Optional
double_press = "menu"    # Optional, or "none": a double press of the button on the stats page of a new remote

[button2]                # Optional: another button. [button3] is the same for a third one. They cannot wake the remote
pin = 0
on_level = 0             # Optional. Level of a pressed button
name = "Side button"     # The settings page of the button has this name
press = "menu"           # On a new remote: "menu", "next_stat", "button_z", "select", "button_c" or "none", see joystick-navigation.md
double_press = "none"    # Optional
double_hold = "none"     # Optional: the second press is held
long_press = "none"      # Optional

[imu]
driver = "qmi8658"
address = 0x6B           # Optional, default 0x6A. Depends on the SA0 pin. Must be 0x6B next to a SY6970
interrupt = 8            # Optional
swap_xy = false          # Optional. How the chip is mounted, see step 4
invert_x = false         # Optional
invert_y = false         # Optional
invert_z = false         # Optional

[haptic]
driver = "drv2605"
enable = 45              # Optional

[buzzer]
pin = 46
on_level = 1             # Optional

[leds]
pin = 38
count = 4                # Optional, default 1

[acc1]                   # A power switch that is on while the remote is on, for example for a button light
pin = 39
on_level = 1             # Optional

[acc2]                   # The same, with a brightness that the user can set
pin = 40
on_level = 0             # Optional
brightness = 20          # Optional. Percent on a new remote
```

`firmware/crates/board/board_file.rs` reads the file and has the exact rules.

### Extend a base

Several remotes can share the same hardware. What they have in common is then in `firmware/boards/base/<name>.toml`, and each
of them only has the rest. This is a whole file for a remote with the CowESP:

```toml
extends = "cowesp_esp32s3"
description = "Example, round 1.43 inch AMOLED on a CowESP"
release = false
leds = false             # The base has LEDs, this remote does not

[display]
driver = "co5300"
shape = "round"
width = 466
height = 466

[touch]
driver = "ft3168"

[input]
joystick_y = 9           # In place of the pin of the base. The button stays
```

- An entry of the board replaces the same entry of the base. All others stay, also those of the same section.
- `<section> = false` leaves out a whole section. It must stand above the first `[section]`.
- A base only has sections: no `description`, no `release`, and no base of its own.
- The checks look at the result, so a base can be incomplete. It is not a board: nothing is built for it alone.
- **A change in a base changes every remote that extends it.** Put only what is on the shared hardware into it.

**Bootloader.** `flash` and `console` also choose the bootloader, for example `firmware/bootloader/qio-usb.bin`. All four
exist, so you do not need ESP-IDF. An update over the air never replaces the bootloader. So get `flash` right before the
first remote leaves your desk. If you are not sure, take `"dio"`. `qio-uart.bin` was never used on a real remote.

## 3. Test on the computer

```sh
export PUBMOTE_BOARD=<board>       # PowerShell: $env:PUBMOTE_BOARD = "<board>"
cd firmware
cargo test --workspace             # All tests with the values of this board
cd ..
python firmware/simulator/simulator.py run --board <board>
python firmware/tools/build.py <board>
```

- The tests check the board file, the pins that the user may choose, and that the code works with the features of the
  board. Some tests compare with recorded data of older boards. They skip a new board and say so.
- `build.py` fails if the image or a stack is too large.
- A panel with a new size: look at every page. `python firmware/simulator/simulator.py capture --board <board>` writes
  pictures of all of them to `build/simulator/snapshots`. Panels with 240 x 240, 466 x 466 and 410 x 502 pixels are known to
  look right.

A pull request then builds and tests the board in jobs of its own. You do not need to change a workflow.

## 4. Test on the remote

Keep the remote away from a board that can move until all of this works.

1. Flash the [self-test image](hardware-tests.md) with `--selftest --merged`. It checks memory, flash, panel, touch, stick,
   button, motion sensor, charger, vibration, buzzer, LED and radio, and says which part does not answer.
2. **Black screen:** check `backlight` and the pins of the panel. **Stripe at an edge:** change `x_gap` or `y_gap`.
   **Wrong colours or a picture that jumps:** the `driver` is probably the wrong one of SH8601 and CO5300.
3. **Touch** must react at the finger. If nothing happens, check `reset` and the address in the self-test log.
4. **Motion sensor:** open the Motion page and lay the remote flat with the screen up. If it says "Turn it over", set
   `invert_z`. Then tilt the remote. If the bubble moves along the wrong direction, set `swap_xy`. If it moves to the lower
   side, set `invert_x` or `invert_y`. You can try these three under **Details**.
5. **Battery:** compare the voltage in the self-test log with a multimeter. If it is wrong, correct `battery_divider`. Then
   charge the remote and watch the charging page.
6. **Stick:** calibrate it, and check that neutral, full forward and full backward are right. Then change `invert_y` if forward
   is backward.
7. **Sleep:** turn the remote off and on with the button at least ten times, also on the charger.
8. Do the rest of the [hardware tests](hardware-tests.md), then a test with a board whose wheels are off the ground.

## 5. Release it

Set `release = true`. The next release and the nightly builds then contain the board, and the web installer and the update
page find it by its name. Before that, check:

- [ ] All steps of the hardware tests passed on a real remote.
- [ ] An update over the air works, in both directions between two builds.
- [ ] `flash` and `console` are final, because of the bootloader.
- [ ] The name is final.
- [ ] The list of supported hardware in the [README](../README.md) has the board, and an assembly guide is in `docs/builds/` if
      others should build it.

[Releases](releases.md) describes how a release is made.

## 6. Add a driver for a new chip

A driver is a file in `firmware/crates/drivers/src/`. It only knows the bus, not the board: it gets an `I2c` from
`embedded-hal-async` (or the `Lcd` of a panel) and its pins. So its tests can run it with a simulated chip.

1. Write the driver next to a similar one: `axp2101.rs` is the shortest charger, `cst816s.rs` the shortest touch controller.
   Write down where the register values come from, and why.
2. Add it to the enum that chooses the driver:

   | Part | Where |
   | --- | --- |
   | Panel | `PanelKind` and `Controller` in `drivers/src/panel.rs` |
   | Touch | `TouchKind` and `Touch` in `drivers/src/touch.rs` |
   | Charger | `Charger` in `services/src/charge/charge_driver.rs` |
   | Motion sensor | `services/src/imu.rs`, which uses the QMI8658 directly today |
   | Vibration | `services/src/haptic.rs`, which uses the DRV2605 directly today |

3. Add its name to `firmware/crates/board/board_file.rs`: the enum of the section, a constant such as `TP_CST816S` in
   `constants`, and the I2C address in `check`.
4. Test it: `drivers/tests/sensors_test.rs`, `sy6970_test.rs` and `panel.rs` show how a simulated chip answers. Test errors of
   the bus too: the remote must keep working without the chip.
5. Add a simulated chip to `firmware/simulator/src/devices.rs` and `hardware.rs`, so that the simulator can run the board.
6. Add a line to the table in step 1 of this page.

`python firmware/tests/tools/check_boundaries.py` checks that the driver does not use something from a higher layer.
