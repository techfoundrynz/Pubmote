# Firmware

| Folder | Content |
| --- | --- |
| `VERSION` | The version of the firmware |
| `boards` | One file per board: pins, chips, display |
| `crates` | The code. `crates/firmware` is the program for the remote, the others also run on a computer |
| `slint` | The pages and their fonts |
| `simulator` | The firmware on a computer, and the pages in a browser |
| `tools` | Build, flash, size report, stack check, simulations of the radio link |
| `tests` | Recorded data and tools for tests |
| `bootloader` | The bootloaders, already built |
| `partitions.csv` | The layout of the flash |

Start all commands in the main folder of the repository:

```sh
python firmware/simulator/simulator.py run                                # run it on the computer
python firmware/tools/build.py pingumote_esp32s3_touch_amoled_132         # build it for one board
python firmware/tools/remote.py flash monitor                              # build it, flash it, show the log
cd firmware && cargo +1.98.1 test --workspace                             # test it
```

- [Development](../docs/development.md): the tools to install, the VS Code extension, flashing, log, crashes, all checks
- [Architecture](../docs/architecture.md) and [design choices](../docs/design-choices.md)
- [Testing](../docs/testing.md) and [hardware tests](../docs/hardware-tests.md)
- [Adding a board](../docs/adding-a-board.md)
- [Releases](../docs/releases.md)
