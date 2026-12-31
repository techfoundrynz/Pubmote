# Testing

Most of the firmware also runs on a computer, so most tests need no remote. What they cannot show is real timing,
stack use, radio behaviour, and the code for the chip itself (`firmware/crates/hal/src/esp`). That needs an
[emulator](#emulator) or a [remote](hardware-tests.md).

[Development](development.md#checks-before-a-pull-request) lists the commands for all checks.

## Kinds of tests

| Tests | Where | What they check |
| --- | --- | --- |
| Crates | `firmware/crates/*/tests`, and `mod tests` in some files | Logic, drivers, tasks, storage, network and screens, against a fake chip |
| Whole firmware | `firmware/simulator/tests` | Start, stick, lost link, pairing, sleep, settings, a game, and the pages |
| Build tools | `firmware/tests/tools/test_*.py` | Boards, package, fonts, reports, and that every callback of the pages has a handler |
| Layers | `firmware/tests/tools/check_boundaries.py` | Which crate may use which other one, and where tasks and threads may start |
| Stack | `firmware/tools/stack_check.py`, run by `build.py` | That the deepest calls of each task fit into its stack |
| Pages in a browser | `firmware/simulator/browser/browser_test.py`, `scripts/simulator_visuals.py` | The browser simulator, and pictures of all pages before and after a change |
| Games | `tests/test_games.py` | The games with the preview on the computer. `firmware/crates/lua/tests/games.rs` runs them in the interpreter of the firmware |
| Radio link | `firmware/tools/comms_sim.py`, `comms_sim_ble.py` | A model of remote and board: lost packets, reconnect, change of channel |
| Web tool, server | `firmware_tool/tests`, `api/tests` | Settings protocol, flashing, release list |
| On a remote | [Hardware tests](hardware-tests.md) | Chips, power, radio, control |

## Tests of the crates

```sh
cd firmware
cargo test --workspace                          # for Pingumote
cargo test -p pm-control --test ble_test        # one file
```

- **The firmware is built for one board**, also in tests. `PUBMOTE_BOARD=<board>` selects another one. CI runs all
  tests for every board. Some tests only run for a board that has the part.
- **Start Cargo in `firmware` or below.** Only there it finds `firmware/.cargo/config.toml`, and without that the
  Bluetooth code does not compile.
- `pm_hal::fake::start()` gives a test a fresh fake chip and a clock that only moves when the test says so. Tasks
  run in a fixed order, and waiting takes no time. [Architecture](architecture.md) tells more.
- `PUBMOTE_LOG=1` shows the log of the firmware. Add `-- --nocapture` to the command.
- The radio tests send random packets for 2 seconds. `PM_FUZZ_SECONDS=100` makes them longer.

One test uses the real servers and is off by default. It only downloads:

```sh
cargo test -p pm-net --test real_network -- --ignored --nocapture
```

### Settings protocol of the web tool

The web tool can run its tests against the settings code of the firmware. In `firmware`, build the program for it:

```sh
cargo build -p pm-services --example settings_console
```

Then set `SETTINGS_CONSOLE_TEST_BIN` to the full path of `firmware/target/debug/examples/settings_console` (with
`.exe` on Windows) and run `pnpm --filter @pubmote/firmware-tool exec vitest run tests/settingsProtocol.test.ts`.

## Recorded data

Many tests compare the firmware with recorded data, which is called "golden" data. It is in `firmware/tests/golden`.
A test only reads it. **If such a test fails, the behaviour has changed.** Find out why. Do not make the data fit.

There are two kinds.

**Recorded from the C++ firmware 0.12.1**, which this firmware replaced. Remotes, boards, settings and the web tool
rely on this behaviour. The programs that recorded it needed the C++ source and are gone. They are in commit
`47bb23b6` under `rust/tests/tools`, and the C++ source is at tag `v0.12.1`. If the behaviour changes on purpose,
change the lines of the data by hand, or replace the test by one that states the new behaviour.

| Data | Content |
| --- | --- |
| `radio/` | Packets, and the times of all radio calls and log lines |
| `input/` | Stick, button, motion sensor, LED, buzzer, input pins of each board |
| `settings/scripts.txt`, `console/settings.txt` | Reading and saving settings, replies to the web tool |
| `panel.txt`, `pmu_*.txt` | Every access to display, touch and charger chips |
| `screens.txt`, `charge_estimator.txt` | Texts of the pages, remaining charge time |
| `ota/cpp_settings.bin` | Settings for the [update test](#update-from-012) |

**Recorded from ESP-IDF and other libraries**, whose formats the firmware must keep:

| Data | From | Recorder in `firmware/tests/tools` |
| --- | --- | --- |
| `nvs/scripts.txt` | Settings storage of ESP-IDF | `nvs_ref/build.py`, `nvs_ref/generate.py` |
| `littlefs/scripts.txt`, `mklittlefs.img` | littlefs, mklittlefs | `lfs_ref/build.py`, `generate.py`, `make_image.py` |
| `ota/image_check.txt`, `ota/boot_select.txt` | Image check and boot selection of ESP-IDF | `image_ref/build.py`, `ota_ref/build.py` |
| `picolibc.txt` | C library of ESP-IDF 6.1 | `picolibc/make.py` |
| `base/adc_curve.txt`, `base/psram_timing.txt`, `rtc_pads.txt` | ESP-IDF | `adc_curve_golden.c`, `psram_timing_golden.c`, `rtc_pads_golden.c` |
| `console/json.txt` | cJSON 1.7.19 | `gen_json_golden.c` |
| `base/partitions.bin` | `gen_esp32part.py` of ESP-IDF 6.1.1 | none |
| `console/sessions.txt`, `console/commands.txt`, `wake_ulp_program.txt` | Console and assembler of ESP-IDF | gone, as above |

You only need a recorder for a new version of a library, or for a longer run. What they need:

| Recorder | Needs |
| --- | --- |
| `nvs_ref`, `image_ref`, `ota_ref` | Windows with Visual Studio 2022 (C++), and the ESP-IDF source |
| `lfs_ref` | The same, but the littlefs source in place of ESP-IDF |
| `adc_curve_golden.c`, `psram_timing_golden.c`, `rtc_pads_golden.c` | gcc and the ESP-IDF source |
| `gen_json_golden.c` | gcc and the cJSON source |
| `picolibc`, `lua_xtensa` | The `xtensa-esp-elf` toolchain and Espressif's QEMU |

The head of each file has the command. For longer runs, some tests read other data from the file in a variable:
`NVS_SCRIPTS`, `LFS_SCRIPTS`, `SETTINGS_SCRIPTS`, `PUBMOTE_JSON_GOLDEN`.

## Emulator

These checks use [Espressif's QEMU](https://github.com/espressif/qemu/releases), version
`esp_develop_9.2.2_20260417`. Put `qemu-system-xtensa` into PATH, or its path into the variable `QEMU`. CI does not
run them. Run them after a change of the start-up, memory, crash handling or updates.

### Start

```sh
python firmware/tools/build.py --merged avaspark_esp32s3_touch_128
python firmware/tests/tools/boot_qemu.py firmware/dist/avaspark_esp32s3_touch_128-v<version>.dev.merged.bin
```

This starts the image and prints its log. It shows whether bootloader, memory, both cores and settings storage work.
It only works with avaspark, because QEMU cannot run octal PSRAM.

QEMU has no ADC. So an unchanged image restarts at the first measurement of the battery, and the script ends with
"the firmware restarted". The head of the script lists what else is missing, and what to change for a test to get
further. `--send` sends a console command, and `--expect` fails if a text is not in the log.

### Update from 0.12

`ota_from_cpp.py` checks that a remote with firmware up to 0.12 can update to this one over the air, and go back:

```sh
python firmware/tests/tools/ota_from_cpp.py <release 0.12>.zip firmware/dist/avaspark_esp32s3_touch_128-v<version>.dev.bin --image-ref <exe>
```

1. The original image check of ESP-IDF accepts the image.
2. The bootloader of the old release starts it from the second place in the flash, and it reads the old settings.
3. Settings, games and the old application have the same bytes afterwards.

`<exe>` is the program that `image_ref/build.py` makes. The download itself is only tested in `pm-net` and on a remote.

### Lua

`lua_xtensa/run.py` runs number formats, math functions, deeply nested scripts and the games in the interpreter,
compiled for the ESP32-S3. It also measures the stack that they need.
Its head has the commands.

## Core dump

`check_coredump.py` checks that Espressif's own tools read a core dump of the firmware. It needs `pip install
esp-coredump`, [Espressif's GDB](https://github.com/espressif/binutils-gdb/releases) and any `.elf` file of the
firmware:

```sh
python firmware/tests/tools/check_coredump.py --elf <file>.elf --gdb xtensa-esp32s3-elf-gdb
```

The dump is `firmware/tests/golden/base/coredump.bin`, which the test `coredump_format` of `pm-hal` writes. After a
change of the format on purpose, run `UPDATE_GOLDEN=1 cargo test -p pm-hal --test coredump_format` and then this
script.

## Pictures of the pages

`compare_ui.py` draws the pages with the browser simulator, which reads the `.slint` files, and with the compiled
pages of the firmware. Both must look the same. It needs `pip install Pillow`:

```sh
python firmware/tests/tools/compare_ui.py --output <folder>
```

With `--device-fonts` the second picture has the fonts of the remote. Then letters differ by a pixel or two.

## What CI runs

| Workflow | When | What |
| --- | --- | --- |
| Firmware CI (`pull-request-ci.yml`) | Pull requests and `master`, for changes of the firmware | Layers, build tools, tests for every board, simulator for every panel size, an image for every board with stack check and size report, Clippy for the chip, settings protocol of the web tool |
| Format Check (`format-check.yml`) | Pull requests | rustfmt, Clippy |
| Simulator previews (`simulator.yml`) | Pull requests that change the pages, tags, releases | Browser simulator and its tests, pictures of all pages compared with the base |
| Game tests (`game-tests.yml`) | Changes of games | `tests/test_games.py` |
| Firmware Tool (`firmware-tool.yml`) | Changes of the web tool or of `docs` | Format, lint, types, tests, build |
| Cloudflare Worker (`cloudflare-worker.yml`) | Changes of the server | The same for `api` |

Firmware CI keeps the images of each pull request for 14 days as artifacts, one for each board.
