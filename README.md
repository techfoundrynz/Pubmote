[![Publish Release](https://github.com/techfoundrynz/PubRemote/actions/workflows/release.yml/badge.svg)](https://github.com/techfoundrynz/PubRemote/actions/workflows/release.yml)

# Pubmote

Welcome to Pubmote!

Pubmote is a feature-rich, ESP-NOW based remote control for VESC based onewheels. Pubmote connects to a VESC Express receiver running the Float Accessories package, which provides a feature-rich platform and easy configuration experience.

> [!TIP]
> Want an easy way to update firmware or flash a new device? Head over to the firmware tool at [https://pubmote.com](https://pubmote.com)

<img width="787" height="721" alt="image" src="https://github.com/user-attachments/assets/419fa512-16eb-4ff9-93be-6c0b65ef92af" />


Suggestions for additional hardware targets are welcomed. For new projects, we recommend using a custom PCB or dev-board the following features:

- Buzzer
- PMU with I2C comms. SY6970 and AXP2101 are currently supported.
- GPIO with RTC supported pins

## Getting started

### Hardware Prerequisites

#### ESP32S3-based controller with a display, and a case.  

**Current implementations:** 
- [WaveShare 1.43in Amoled display](https://www.waveshare.com/esp32-s3-touch-amoled-1.43.htm?sku=30106) (see: [example build](/docs/builds/leaf-blaster.md))
    - [ZiNc Snowmote 2](/docs/builds/snowmote2.md) by ZiNc
    - [ZiNc Leaf Blaster remix case](https://www.printables.com/model/1265591) by ZiNc
    - [Leaf Blaster case](https://www.printables.com/model/1191785) by Markoblaster
- [WaveShare 1.28in LCD display](https://www.waveshare.com/esp32-s3-touch-lcd-1.28.htm)
    - [VX4 Case](https://www.printables.com/model/835158-pubmote) by ThePoro
    - Full development kit from [Avaspark](https://avaspark.com/products/pubmote-dev-kit) including a case, display, joystick, and other parts

- NO LONGER SUPPORTED: The ["Cowmote"](https://cowpowersystems.com/product/1) from ExcessRaccoon uses the [LilyGo T-Display S3 Amoled (1.43in)](https://lilygo.cc/products/t-display-s3-amoled-1-64?variant=44507650556085) (see: [example build](/docs/builds/snowmote.md))
    - [SnowMote case](https://www.printables.com/model/1143449) by ZiNc
    - [Finger Blaster case](https://www.printables.com/model/1159060) by Markoblaster

#### A Joystick. Options:
- [PS5 hall joystick](https://www.aliexpress.us/item/3256806823053436.html)
- [Nintendo Switch joystick](https://vi.aliexpress.com/item/1005006746686389.html)

#### VESC Express receiver. Options:
- [Building your own](https://forum.esk8.news/t/79789/17)
- [Trampa VESC Express Module](https://trampaboards.com/vesc-express--p-34857.html)
- [AvaSpark RGB Mini](https://avaspark.com/products/avaspark-rgb-mini)
- [CustomWheel VESC Express Module](https://customwheel.shop/accesories/vesc-express-module-wifi-bt)
- And many others...

## Setup and Usage

- Not sure where to get started with a Pubmote build? Check out an example build like the [Leaf Blaster](/docs/builds/leaf-blaster.md)!
- For instructions on first-time setup, pairing, and usage, see the [quick start guide](/docs/quick-start.md).

## Issues

[Create an issue](https://github.com/techfoundrynz/Pubmote/) on GitHub or post in the Pubmote channel within the PubWheel Discord server

## For Developers

The firmware is written in Rust and runs on the ESP32-S3 without an operating system below it
([esp-hal](https://github.com/esp-rs/esp-hal) and [Embassy](https://embassy.dev)). The pages are made with
[Slint](https://slint.dev).

### Try it without a remote

The simulator runs the whole firmware in a window on your computer, with a simulated board, charger, sensors and Wi-Fi.
It needs [Rust](https://rustup.rs) 1.98.1, Python 3.11 or later and a C compiler:

```sh
rustup toolchain install 1.98.1
python firmware/simulator/simulator.py run
```

[Simulator](docs/simulator.md) lists its options and what it cannot do. It also describes a second simulator, which shows
only the pages, in a browser. A pull request that changes the pages gets that one at
`https://pubmote.com/simulator/pr-<number>/`, with a comparison of all pages before and after. A release gets it at
`https://pubmote.com/simulator/releases/<tag>/`.

### Build the firmware

Install the [tools](docs/development.md#tools), then build one board:

```sh
python firmware/tools/build.py pingumote_esp32s3_touch_amoled_132
```

The results are in `firmware/dist`. [Development](docs/development.md#flash) tells how to write them to a remote without
losing its settings.

### Folders

| Folder | Content |
| --- | --- |
| [`firmware`](firmware/README.md) | The firmware: code, board files, pages, simulator, build tools, tests |
| `fs/games` | The games. They are Lua files that can be installed one by one |
| `firmware_tool` | The web tool at [pubmote.com](https://pubmote.com): flashing, settings, console |
| `api` | The server that tells remotes and the web tool about new releases |
| `scripts`, `tests` | Tools for games, live preview and previews on the website, and their tests |
| `docs` | The documents below |

The receiver on the VESC Express is in another repository, `express_accessories`:

- [Float Accessories](https://github.com/techfoundrynz/express_accessories/tree/main/float_accessories) is the package
  that you install on the board.
- [`lib_pubmote`](https://github.com/techfoundrynz/express_accessories/tree/main/lib_pubmote) is only the
  receiver, for use in your own package. Its README shows a complete example.

### Documents

| Start here | |
| --- | --- |
| [Development](docs/development.md) | Tools, build, flash, log, crashes, checks, live preview of the pages |
| [Architecture](docs/architecture.md) | Crates, tasks, and the rules for new code |
| [Design choices](docs/design-choices.md) | Why it is built this way |
| [Known issues](docs/known-issues.md) | What does not work, and what to look out for |
| [Adding a board](docs/adding-a-board.md) | Board file, drivers, tests |

| Tests and releases | |
| --- | --- |
| [Testing](docs/testing.md) | Kinds of tests, recorded data, emulator |
| [Hardware tests](docs/hardware-tests.md) | Test plan for a new firmware on a real remote |
| [Releases](docs/releases.md) | Version, nightly builds, names of the files |
| [Simulator](docs/simulator.md) | The firmware on a computer, the pages in a browser |

| Parts of the firmware | |
| --- | --- |
| [Slint](docs/slint.md), [render performance](docs/render-performance.md) | Drawing, page changes, measurements |
| [Charging](docs/charging.md) | Charge screen, wake by the charger, shipping mode |
| [Updates over the air](docs/ota.md) | Release list, download, server |
| [Wi-Fi menu](docs/wifi-menu.md) | Network setup and text entry on the remote |
| [Pets](docs/pets.md) | Gallery, server, format and memory of the animated pets |
| [Joystick navigation](docs/joystick-navigation.md) | Using the pages with a stick and one button |
| [Raise to high brightness](docs/raise-to-hbm.md) | Motion sensor and brightness |
| [Settings console](docs/settings-console.md) | Settings over USB |
| [Installable games](docs/installable-games.md) | Writing and installing games |
