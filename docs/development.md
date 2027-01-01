# Development

Everything to build, flash and debug the firmware. To see it without a remote, use the [simulator](simulator.md).

- [Tools](#tools)
- [VS Code](#vs-code): build, flash and log with one click
- [Build](#build)
- [Flash](#flash)
- [Log and console](#log-and-console)
- [Crashes](#crashes): backtrace and core dump
- [Frame rate and memory](#frame-rate-and-memory)
- [Checks before a pull request](#checks-before-a-pull-request)
- [Live preview of the pages](#live-preview-of-the-pages)
- [Slint](#slint): a local checkout, a new release
- [Bootloader](#bootloader)

All commands start in the main folder of the repository, unless a `cd` says otherwise. `<board>` is the name of a
file in `firmware/boards` without `.toml`. `<port>` is the serial port of the remote, such as `COM4` or
`/dev/ttyACM0`.

## Tools

Use these versions. The workflows use them too (`.github/actions/firmware-toolchain/action.yml`).

| Tool | Version | For |
| --- | --- | --- |
| [Rust](https://rustup.rs) | 1.98.1 | tests, simulator |
| [espup](https://github.com/esp-rs/espup) | 0.19.0 | installs the next two |
| Rust for Xtensa | 1.100.0.0 | the firmware |
| `xtensa-esp-elf` GCC | comes with espup | links the firmware, compiles Lua |
| Python | 3.11 or later | the build tools |
| [esptool](https://github.com/espressif/esptool) | 5.7.0 | makes the image, writes it to the remote |
| [mklittlefs](https://github.com/earlephilhower/mklittlefs/releases/tag/3.2.0) | 3.2.0 | the file system with the games |

```sh
rustup toolchain install 1.98.1 --component clippy --component rustfmt
cargo install espup --version 0.19.0 --locked
espup install --targets esp32s3 --toolchain-version 1.100.0.0
python -m pip install esptool==5.7.0
```

- **espup** writes a script that puts the GCC into PATH: `export-esp.sh`, on Windows `export-esp.ps1`, in your home
  folder. Run it in each shell that builds the firmware (`. ~/export-esp.sh`, `. ~\export-esp.ps1`).
- **esptool:** the Python of Linux and Homebrew may refuse `pip` ("externally managed"). For `remote.py` and the
  [VS Code](#vs-code) extension you can put it into a folder instead. **Check tools** does the same:

  ```sh
  python -m pip install --upgrade --target build/remote/python esptool==5.7.0
  ```
- **mklittlefs** must be in PATH, or `MKLITTLEFS` must hold the path of the program.
- **Linux:** the Slint compiler needs `libfontconfig1-dev`. The window of the simulator also needs
  `libxkbcommon-dev` and `libwayland-dev`.
- **Windows:** Rust needs the Visual Studio Build Tools with "Desktop development with C++".
- **macOS:** `xcode-select --install`.
- Tests and simulator need a C compiler for the computer, because the Lua interpreter is C.

ESP-IDF is not needed.

## VS Code

1. Install Rust and Python.
2. Open the folder of this repository. In **Extensions**, look for **Pubmote** under **Recommended** and choose
   **Install Workspace Extension**.
3. Choose **Check tools** in the new **Pubmote** sidebar. It installs the other [tools](#tools) that are missing or have
   another version. For **Simulator** alone you can skip this.

The extension is in `.vscode/extensions/pubmote`. It needs no build and is not in the marketplace. After you change it,
use **Developer: Reload Window**.

| Button | |
| --- | --- |
| **Board** | The remote you build for |
| **Port** | Where the remote is connected. **Auto** takes the one that you flashed before |
| **Build** | Also `Ctrl`+`Shift`+`B` (`Cmd`+`Shift`+`B` on a Mac). Compile errors show in **Problems** |
| **Flash** | Builds and writes the application. Settings, pairings, Wi-Fi and games stay |
| **Flash and monitor** | The same, then shows the log |
| **Monitor** | Shows the log and takes [commands](#log-and-console). `Ctrl`+`C` ends it |
| **Simulator** | Builds the firmware for your computer and opens it in a window. Click again to restart, or use the stop button next to it. See [below](#simulator) |
| **Write file system** | Writes the games of `fs/games`. Replaces all games on the remote, also your own |
| **Erase everything and flash** | [Starts from zero](#start-from-zero) |
| **Clean** | Deletes what Cargo compiled. The next build takes much longer |
| **Check tools** | See above |

The status bar shows the board and the port of the remote. Click them to choose others. Next to them are **Build**,
**Flash**, **Flash and monitor** and **Monitor**. For keys of your own, look for `Pubmote` in **Preferences: Open Keyboard
Shortcuts**.

- **Keep the vehicle switched off**, see [Flash](#flash).
- The first time you flash a remote, you choose its port. Later the extension takes this remote by itself. It asks again
  at another USB socket, for another board, or if two known remotes are connected.
- A monitor from here closes when you flash. Close other programs that use the port yourself. If the remote restarts or
  sleeps, the monitor waits until it is back.
- The extension finds the GCC of espup in your home folder. You do not need to run its script.
- It also keeps the [live preview of the pages](#live-preview-of-the-pages) up to date.

Without VS Code: `python firmware/tools/remote.py flash monitor`, and `--help` for the other commands.

### Simulator

The [simulator](simulator.md#whole-firmware) runs the whole firmware for the chosen board, without a remote. It needs
Rust, a C compiler and, on Linux, the libraries [above](#tools), but no tools for the chip. The first build takes a
few minutes. You can flash and monitor while it runs.

To write a game: open **games** in the list of the second window, start your game, and change its file in `fs/games`. It
starts again when you save. Errors are on the screen and in the terminal. Settings, pairing and high scores stay for
the next time.

## Build

```sh
python firmware/tools/build.py pingumote_esp32s3_touch_amoled_132
python firmware/tools/build.py --help      # all boards and options
python firmware/tools/build.py             # every board of a release
```

This compiles, makes the image, packs it and shows the memory use. It fails if the image does not fit, or if the
deepest calls of a task need more stack than its thread has (`firmware/tools/stack_check.py`). The results are in
`firmware/dist`:

| File | Use |
| --- | --- |
| `<board>-v<version>.dev.zip` | Everything for the web tool |
| `<board>-v<version>.dev.bin` | The application alone |
| `<board>-v<version>.dev.elf` | To read backtraces and core dumps. **Keep it as long as the image is on a remote** |
| `<board>-v<version>.dev.merged.bin` | Only with `--merged`: the whole flash in one file |

`dev` is the variant, see `--variant`. The version comes from `firmware/VERSION`.

To see only compile errors, start Cargo in the folder of the program. Only there it finds the settings for the chip:

```sh
cd firmware/crates/firmware
PUBMOTE_BOARD=pingumote_esp32s3_touch_amoled_132 cargo +esp check --release
```

In PowerShell, set the variable first: `$env:PUBMOTE_BOARD = "pingumote_esp32s3_touch_amoled_132"`. Without it,
Cargo builds for the Pingumote.

## Flash

**Keep the vehicle switched off** while you flash and test: the remote connects to a paired board by itself. For a
version that changes how the remote controls a board, follow the [hardware tests](hardware-tests.md).

### Keep the settings

```sh
python -m esptool --chip esp32s3 -p <port> erase-region 0xE000 0x2000
python -m esptool --chip esp32s3 -p <port> write-flash 0x10000 firmware/dist/<board>-v<version>.dev.bin
```

The second command writes only the application. Settings, paired boards, Wi-Fi and games stay.

The flash has two places for the application, and an update over the air changes from one to the other. The first
command clears the note about which one starts, so that the remote starts the first one, at `0x10000`. You need it
once after an update over the air. **Without it, the remote goes on starting the version of the update.**

The [web tool](https://pubmote.com) can write the `.zip`. Without "erase", settings and pairings stay too, but the
games are those of the package, and it does not change which application starts. So run the first command before it
if the remote had an update over the air.

### Start from zero

This writes the whole flash. **It clears settings, pairings, Wi-Fi, high scores and your own games.**

```sh
python firmware/tools/build.py --merged <board>
python -m esptool --chip esp32s3 -p <port> write-flash 0 firmware/dist/<board>-v<version>.dev.merged.bin
```

Never put a `.merged.bin` into a release, see [releases](releases.md).

### The computer does not find the remote

In deep sleep the USB port is off. Hold the power button for a second, or connect USB again, and start the command
at that moment. If the firmware crashes too early, connect GPIO 0 to ground (the BOOT button, if the board has one)
while you connect USB. Then the chip waits for `esptool`.

## Log and console

The remote prints its log and takes commands on the same serial port. Use the terminal of the [web
tool](https://pubmote.com), which can also save the log, or the one that comes with `esptool`:

```sh
python -m serial.tools.miniterm <port> 115200 --dtr 0 --rts 0
```

- `--dtr 0 --rts 0` matters: these two lines can reset the remote when a program opens the port.
- `Ctrl` + `]` ends it. It also ends when the port goes away. Start it again then.
- To save the log, add `| tee remote.log`, in PowerShell `| Tee-Object remote.log`.
- The console starts after the splash screen. Type `help` for all commands, and `reboot` to see a start from the
  beginning.
- The log can contain network names and addresses. Look through it before you publish it.

Useful commands:

| Command | |
| --- | --- |
| `version` | Version, variant, board, build ID |
| `diagnostics` | Free memory, the link to the board and the last connection logs as JSON |
| `diagnostics clear` | Empties these logs |
| `stacks` | How much of each stack was never used since the start |
| `settings`, `save_settings` | See [settings console](settings-console.md) |
| `coredump_info`, `coredump_print`, `coredump_erase` | See below |
| `crash` | Crashes on purpose |

`diagnostics` is also what the web tool saves with **Download device diagnostics**. The remote keeps the last 16 KB
of log lines about Bluetooth, Wi-Fi, connection, updates, memory and power in PSRAM, until it restarts. Lines of
settings and console are never in there. Three counters tell what is missing: `overwritten` (old lines that made
room), `truncated` (lines that were too long) and `dropped` (lines that came while the memory was in use).
`internal_min` is the least free internal memory since the start.

## Crashes

After a crash the remote prints the reason and a backtrace, saves a core dump and restarts. If several starts in a
row crash, it keeps the core dump of the first one.

**You need the `.elf` file of exactly this build.** The crash text ends with `ELF file SHA256:` and the first digits
of the hash of the right file.

### Backtrace

The terminal of the web tool decodes it when you load the `.elf` file there. On the command line, give all addresses
after `Backtrace:` to the tool of the GCC that espup installed:

```sh
xtensa-esp32s3-elf-addr2line -pfiaC -e firmware/dist/<board>-v<version>.dev.elf 0x42015678:0x3fca0e00 0x42001234:0x3fca0e20
```

The functions that the compiler merged into others are listed with "inlined by".

### Core dump

A core dump has the registers and stacks of all threads, but not all memory. A task of Embassy has no stack of its
own, so you see the thread that ran it.

`coredump_info` in the console says whether there is one, and `coredump_print` prints its backtrace. To read all of
it, copy the partition from the remote and open it with [esp-coredump](https://github.com/espressif/esp-coredump)
and [Espressif's GDB](https://github.com/espressif/binutils-gdb/releases), which espup does not install:

```sh
python -m pip install esp-coredump
python -m esptool --chip esp32s3 -p <port> read-flash 0xFF0000 0x10000 coredump.bin
python -m esp_coredump --chip esp32s3 info_corefile --gdb xtensa-esp32s3-elf-gdb \
  --core coredump.bin --core-format raw firmware/dist/<board>-v<version>.dev.elf
```

## Frame rate and memory

| Build with | Shows |
| --- | --- |
| `build.py --fps` | The frame rate on the screen |
| `build.py --perf-log` | In the log, the average of 60 frames: time for layout, drawing and waiting for the panel, and the part of the screen that was drawn |
| `PUBMOTE_DEBUG_MEMORY=1` in the environment | In the log, every 2 seconds: free memory, longest run of a task, and unused stack of each executor |

These are for development only. [Render performance](render-performance.md) explains the numbers.

For the use of flash and RAM, `build.py` prints a report. Compare two builds with

```sh
python firmware/tools/size_report.py new.elf --compare old.elf
```

## Checks before a pull request

The workflows run all of these. [Testing](testing.md) explains the tests.

| Check | Command |
| --- | --- |
| Tests for one board | `cd firmware`, then `PUBMOTE_BOARD=<board> cargo test --workspace` |
| Simulator | `python firmware/simulator/simulator.py test` |
| Clippy | `cargo clippy --workspace --all-targets -- -D warnings` in `firmware` and in `firmware/simulator`, `cargo clippy -- -D warnings` in `firmware/simulator/window` |
| Clippy for the code that only the chip has | See below |
| Format | `cargo fmt --all` in `firmware`, `firmware/crates/firmware`, `firmware/simulator`, `firmware/simulator/window` and `firmware/simulator/browser` |
| Layers of the crates | `python firmware/tests/tools/check_boundaries.py` |
| Build tools, fonts | `python -m unittest discover -s firmware/tests/tools -p "test_*.py"` |
| Games | `python -m pip install -r fs/games/requirements-dev.txt`, then `python -m unittest discover -s tests -p "test_games.py"` |
| Web tool and server | `pnpm install`, `pnpm lint`, `pnpm format:check`, `pnpm --filter @pubmote/firmware-tool test`, `pnpm --filter @pubmote/api test` |

Use Rust 1.98.1 for the Cargo commands. Other versions format and warn differently. If your default is another one,
write `cargo +1.98.1`.

The parts of the hardware layer for the chip only compile with the Xtensa toolchain:

```sh
cd firmware/crates/firmware
cargo +esp clippy --locked --release -- -D warnings
cargo +esp clippy --locked --release --manifest-path ../../Cargo.toml -p pm-app -- -D warnings
```

## Live preview of the pages

The pages use properties that only [our fork of Slint](https://github.com/techfoundrynz/slint) has, such as
`arc-center-x`. The language server in the Slint extension of VS Code does not know them and shows no preview. This
script gets the one of our fork, in the version that the firmware uses:

```sh
python scripts/sync_slint_lsp.py
```

The [Pubmote extension](#vs-code) runs it each time you open the folder, and asks to reload the window if there is a new
version. `--restore` goes back to the server of the Slint extension, and `--help` lists the other options.

> [!IMPORTANT]
> The script writes `.vscode/settings.json` new each time, from `.vscode/settings.shared.json`. Put settings for everybody
> into the shared file, and your own into the user settings of VS Code.

The preview shows shape and layout. It draws arcs in another way than the remote, so it says nothing about the exact
pixels.

## Slint

The renderer and the language are in [our fork](https://github.com/techfoundrynz/slint), not in this repository.

**Try a change** with a checkout of the fork that has the same Slint version as the firmware:

```sh
python firmware/tools/build.py --slint <folder of the checkout> <board>
```

This tells Cargo to take the Slint crates from that folder, for this build only (`patch` on the command line).
`Cargo.toml` and `Cargo.lock` stay as they are.

**Use a new release** of the fork:

1. Change the tag `mcu-v...` in each `Cargo.toml` that names it: `firmware`, `firmware/simulator`,
   `firmware/simulator/window`, `firmware/simulator/browser` and `firmware/crates/firmware`. All must name the same
   one.
2. Run `cargo fetch` in the first four folders and `cargo +esp fetch` in `firmware/crates/firmware`. It writes the five
   `Cargo.lock` files.
3. Run the checks above. Commit the lock files too.

## Bootloader

The bootloader is the one of ESP-IDF 6.1.1, without changes. `firmware/bootloader` holds it in four forms, for the
flash mode and the console of a board. The board file decides which one a package gets. An update over the air never
replaces the bootloader of a remote, so the firmware must also start from old ones.

You only build it again for another ESP-IDF version or other settings. The head of
`firmware/tools/build_bootloader.py` lists what that needs:

```sh
python firmware/tools/build_bootloader.py --idf <ESP-IDF folder> --check    # compares with the files in the repository
python firmware/tools/build_bootloader.py --idf <ESP-IDF folder>
```

The same source always gives the same bytes.
