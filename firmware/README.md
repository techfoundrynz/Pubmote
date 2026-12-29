# Pubmote remote firmware in Rust

The firmware of the remote on `esp-hal`, without ESP-IDF and FreeRTOS. It runs on the same boards, reads the same
`platformio.ini`, `sdkconfig.<board>`, `.slint` files and games as the C++ firmware in `../firmware`, and speaks the
same protocols.

- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md): layers, tasks, rules
- [docs/CHOICES.md](docs/CHOICES.md): why it is built this way
- [docs/FEATURES.md](docs/FEATURES.md), [docs/TESTS.md](docs/TESTS.md): every feature and test of the C++ firmware
- [docs/CPP_BUGS.md](docs/CPP_BUGS.md): bugs found in the C++ firmware. Four are fixed here, one needs a decision
- [docs/HARDWARE_TESTS.md](docs/HARDWARE_TESTS.md): how to try it on a remote, step by step. Only the self-test image has run on one yet
- [docs/areas](docs/areas): details of each part

All commands start in the main folder of the repository, unless a `cd` says otherwise.

## Tools

Install these once. The versions are the ones the firmware was built with.

| Tool | Version | For |
| --- | --- | --- |
| [Rust](https://rustup.rs) | 1.98.1 | tests on a PC |
| [`espup`](https://github.com/esp-rs/espup) | 0.19 or later | installs the next two |
| Xtensa Rust | 1.100.0.0 | the firmware |
| `xtensa-esp-elf` GCC | 15.2.0 | links the firmware, compiles Lua |
| Python | 3.11 or later | the tools |
| `pip install esptool==5.7.0` | 5.7.0 | makes the image |
| `mklittlefs` | 3.2.0 | the file system with the games; PlatformIO installs it for the C++ firmware |

    rustup toolchain install 1.98.1
    espup install --targets esp32s3 --toolchain-version 1.100.0.0

`espup` writes a script that sets PATH (`export-esp.sh`, or `export-esp.ps1` on Windows). Run it in each shell that
builds the firmware. The Slint compiler needs `libfontconfig1-dev` on Linux, and tests of Lua need a C compiler.

ESP-IDF is not needed. See "Bootloader" below.

## Build and pack

    python firmware/tools/build.py pingumote_esp32s3_touch_amoled_132
    python firmware/tools/build.py                     # the boards of a release
    python firmware/tools/build.py --all --variant release

This compiles, makes the image, packs it and prints the memory use. The results are in `firmware/dist`, with the names
of the C++ build:

| File | Use |
| --- | --- |
| `<board>-v<version>.<variant>.zip` | everything that the firmware tool flashes |
| `<board>-v<version>.<variant>.bin` | the application alone, for an update over the air |
| `<board>-v<version>.<variant>.elf` | to read core dumps and backtraces |
| `<board>-v<version>.<variant>.merged.bin` | one file for address 0. **It erases settings and pairings.** |

The firmware version comes from `platformio.ini`. The text of `python firmware/tools/build.py --help` lists the environment
variables.

For a quick check without packing, start Cargo in the firmware crate, because only there it finds its settings:

    cd firmware/crates/firmware
    PUBMOTE_BOARD=pingumote_esp32s3_touch_amoled_132 cargo +esp check --release

## Flash

**The first time, follow [HARDWARE_TESTS.md](docs/HARDWARE_TESTS.md).** It starts with the self-test image, which cannot move a board,
and tells how to go back to the C++ firmware.

To replace only the application and keep bootloader, settings and games:

    python -m esptool --chip esp32s3 -p <port> erase-region 0xE000 0x2000
    python -m esptool --chip esp32s3 -p <port> write-flash 0x10000 firmware/dist/<board>-v<version>.<variant>.bin

The first command makes the remote start the first of its two application slots. The `.zip` also works with the web tool.

**A remote with a C++ release can also update over the air**, from its Update page. Settings, paired boards and games stay. See
[docs/areas/store.md](docs/areas/store.md#going-from-c-to-rust-over-the-air).

## Self-test

    python firmware/tools/build.py --selftest pingumote_esp32s3_touch_amoled_132

This image checks the parts of the remote and prints `PASS` or `FAIL` for each on the console. It never sends control packets.
[docs/areas/console.md](docs/areas/console.md) lists its commands.

## Simulator

The whole firmware in a window on the PC, with a simulated board, charger, sensors and Wi-Fi networks:

    python firmware/simulator/simulator.py run
    python firmware/simulator/simulator.py run --width 240 --height 240    # another display

The window has controls for the stick, the button and the board. More options:

| Option | |
| --- | --- |
| `--state <folder>` | keeps settings and games there. Without it, each run starts with a paired and calibrated remote |
| `--new` | starts a remote from the factory |
| `--console` | connects the terminal to the USB console of the remote |
| `--script <file>` | runs commands from a file, without a window |

[docs/areas/tools.md](docs/areas/tools.md) tells what is simulated and what is not.

## Tests

    cd rust
    cargo test --workspace                                        # on a PC
    cargo clippy --workspace --all-targets -- -D warnings
    python -m unittest discover -s tests/tools -p 'test_*.py'     # boards, fonts, package tools
    python simulator/simulator.py test                            # the whole firmware in the simulator

- `tests/tools/check_coredump.py` lets Espressif's `esp-coredump` and GDB read a core dump of this firmware.
- `tests/tools/boot_qemu.py` boots a packed avaspark image in Espressif's QEMU and prints the console. Read its header for what
  QEMU cannot do.
- `tests/tools/ota_from_cpp.py` checks the update from a C++ release to a Rust image, with the settings and games of the C++ firmware.
- `tools/size_report.py` compares two builds, also with the C++ firmware.
- `tools/stack_check.py` checks that the deepest calls of every task fit into its stack. `tools/build.py` runs it for each image.

## Bootloader

The second-stage bootloader stays the one of ESP-IDF 6.1.1. An update over the air never replaces it, so the Rust
firmware must start from it anyway. `firmware/bootloader` holds the three variants that the five boards need: flash mode
QIO or DIO, and messages on USB or UART.

**No remote needs a new bootloader for the Rust firmware.** In QEMU, the avaspark image starts from the bootloaders of the
C++ releases 0.9.0 (ESP-IDF 5.5.0), 0.11.0 (6.1.0) and 0.12.0 (6.1.1) as from our own. The partition table is the same in all of them. A
Pingumote started it from its C++ bootloader (ESP-IDF 6.1.0).

Nothing in the port is a workaround for an old bootloader, and speed, memory and start time would hardly change with a new one: clocks,
PSRAM and the code copy belong to the application. A new one would allow these, for C++ as well:

- **Going back by itself after a bad update** (`CONFIG_BOOTLOADER_APP_ROLLBACK_ENABLE`). Today a new image counts as good at once. If it cannot
  start, only USB helps. This is the one clear gain. The firmware would then confirm itself after a good start.
- Signed images or encrypted flash, which nobody asked for.
- A bootloader in Rust. It would remove one C part, but gives the user nothing.

The price: an update over Wi-Fi writes only the application. A new bootloader needs USB, or an application that overwrites address 0
itself. If the power fails in that second, the remote only starts again after flashing over USB. The web tool writes the bootloader with
every full install. Today's C++ firmware would also start from a bootloader with rollback, but it never confirms itself. So when the Rust firmware
installs a C++ version over Wi-Fi, it would have to mark that image as good at once, as today. Going back over USB stays the same.

They are built from the unchanged ESP-IDF source with `sdkconfig.<board>`. Build them again after a change of the
ESP-IDF version or of the boot settings; `tools/build.py` stops if the settings no longer fit:

    git clone --branch v6.1.1 --depth 1 https://github.com/espressif/esp-idf.git
    cd esp-idf
    git submodule update --init components/bootloader/subproject/components/micro-ecc/micro-ecc
    python tools/idf_tools.py install --targets esp32s3 cmake ninja xtensa-esp-elf
    python tools/idf_tools.py install-python-env

Put the installed tools into PATH, and then run in this repository:

    <ESP-IDF python> firmware/tools/build_bootloader.py --idf <esp-idf folder>
    <ESP-IDF python> firmware/tools/build_bootloader.py --idf <esp-idf folder> --check    # only compare

The same source always gives the same bytes. Compared with the bootloader of the C++ build, the sizes of all parts
are equal; the build date, the version text (`v6.1.1`, there `6.1.1`), the highest chip revision in the header (0.99,
there unlimited) and the order of the functions differ.
