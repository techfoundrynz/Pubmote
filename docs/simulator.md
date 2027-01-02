# Simulator

There are two:

| | Runs | For |
| --- | --- | --- |
| [Whole firmware](#whole-firmware) | All tasks of the firmware, in a window on your computer. Around it are a simulated board, charger, sensors and Wi-Fi | Trying the remote, developing, tests |
| [Pages in a browser](#pages-in-a-browser) | Only the pages, with made-up data | Previews of pull requests and releases, comparing pictures |

Both need Rust, a C compiler and Python, see [Development](development.md#tools). The first build takes a few
minutes. All commands start in the main folder of the repository. Results go to `build/`.

## Whole firmware

```sh
python firmware/simulator/simulator.py run
```

In VS Code, use **Simulator** in the [Pubmote sidebar](development.md#vs-code). It builds for the chosen board and keeps
its state in `build/simulator/state/<board>`. Delete this folder to start from the beginning. Without VS Code,
`python firmware/tools/remote.py simulator` does the same.

| Command | Does |
| --- | --- |
| `run` | Opens the remote and a window with controls. This is the default |
| `build` | Only builds |
| `test` | Tests the start, stick, lost link, pairing, sleep, settings, a game and the pages |
| `capture` | Writes a picture of every page to `build/simulator/snapshots`, or to `--snapshot-dir <folder>` |

| Option | Meaning |
| --- | --- |
| `--board <board>` | Another board than the Pingumote: the name of a file in `firmware/boards`, without `.toml` |
| `--state <folder>` | Keeps settings, high scores and pairing there for the next start. Without it, they last until you close the window |
| `--new` | Starts as a new remote. Otherwise it is calibrated and paired with the simulated board |
| `--console` | Connects the [console](settings-console.md) of the remote to your terminal |
| `--script <file>` | No windows: runs the commands in this file |

The log of the firmware appears in the terminal.

### Controls

- **Touch**: click and drag on the remote.
- **Stick**: arrow keys, or the buttons and sliders in the other window. Tab and Shift+Tab go to the next and
  previous item.
- **Button**: Enter. Escape is a double press. Hold Enter to turn the remote off, with both footpads off. 2 and 3 are
  the other buttons of the remote, if it has them.
- **Everything else**: the window with controls sets speed, batteries, charging, signal strength, footpads and the
  connection. It can also open any page, and choose what the board says about its lights: ready, none set up,
  brightness from Refloat, or an old version that does not answer.
- **Lock**: the [script](#scripts) command `board-lock` sets the lock of the board: `on`, `off`, `moved`, `alarm`,
  `after-alarm`, `disabled` for a Refloat that is disabled by other means, `riding` for a board that refuses, or `old` for one that
  does not answer.
- **BMS**: the board has one with 20 cells. The [script](#scripts) command `bms` changes it: `bms 50 4.15 0.1` for 50
  cells around 4.15 V that are up to 0.1 V apart, `bms old` for one that has gone quiet, and `bms off` for none.

When the remote sleeps, Enter or the charger wakes it.

There are three Wi-Fi networks. "Workshop" has the password `pubmote-1234`, "Guest" is open, and "Neighbour" always
refuses. None leads to the internet, so a search for updates fails.

### Games

All games of `fs/games` are installed at each start. Open them with **games** in the list of the window with controls,
or on the remote as [described there](installable-games.md). When you save, add or delete a file in `fs/games`, the
simulator takes it over at once, and a game on the screen starts again. Errors of a game are on the screen and in the log.
As on the remote, a high score is saved when you leave the game.

### Scripts

A script has one command in each line, for example:

```text
speed 28
wait 1000
screenshot stats.png
flick 0 1
status
quit
```

All commands are listed at the top of `firmware/simulator/src/commands.rs`.

### Limits

- Drivers, tasks, radio protocol and storage are the real ones. The chips below them are models in
  `firmware/simulator/src`.
- No Bluetooth board, only ESP-NOW. The tests of the control crate cover Bluetooth.
- It says nothing about speed, memory or timing on the remote. A game that is too slow for the remote runs here, only
  the limit of 200,000 steps stops it.
- Vibration, sound, LED and brightness only show in the log.
- It only knows the panel sizes of the boards. For others, use the browser simulator.

## Pages in a browser

```sh
rustup toolchain install stable --target wasm32-unknown-unknown
python firmware/simulator/browser/browser.py serve
```

Then open `http://127.0.0.1:8080`. You can choose between 466x466, 240x240 and 410x502.

| Command | Does |
| --- | --- |
| `serve` | Builds the page and serves it. `--port` changes the port. This is the default |
| `build` | Builds the page into `build/simulator/web-dist` |
| `run` | Shows the same in a window, without a browser |
| `capture` | Writes a picture of every page to `--snapshot-dir` |
| `test` | Checks the pages and their callbacks without a window |

`run`, `capture` and `test` take a panel size with `--width` and `--height` (120 to 1200), and `--square` for one
without round edges. `--ui-root <folder>` draws the pages of another checkout.

No code of the firmware runs here. It reads the `.slint` files at the start and draws letters from the font files, so a
character that is missing on the remote still shows. See [Fonts](slint.md#fonts).

### Comparing pictures

```sh
git worktree add ../base master
python scripts/simulator_visuals.py --base-root ../base
```

This draws all pages of both versions, in three panel sizes, and writes `build/visual-report/report/index.html`:
pictures before and after, changed pixels, and a slider between them. A pixel counts as changed if a colour differs
by more than 2 of 255 (`--pixel-threshold`). Changes are not an error, unless you add `--fail-on-change`. If drawing
fails, look at `build/visual-report/render.log`.

### Tests

```sh
python -m pip install -r firmware/simulator/browser/requirements-test.txt
python -m playwright install chromium
python firmware/simulator/browser/browser.py build
python firmware/simulator/browser/browser_test.py --dist build/simulator/web-dist --output build/simulator/browser-tests
```

It opens the page in Chromium and swipes, opens settings and connects, for each panel size. The scripts for reports and
publication have tests too: `tests/test_simulator_visuals.py`, `tests/test_pages_publish.py` and
`node --test tests/simulator_publish_test.cjs`.

### Previews on the web

The workflow **Simulator previews** runs for pull requests that change the pages, and for tags and releases. It runs
the tests above and compares the pictures with the base of the pull request, or with the tag before. **Publish
simulator previews** then puts the result on GitHub Pages:

| For | Address |
| --- | --- |
| Pull request | `https://pubmote.com/simulator/pr-<number>/` |
| Release | `https://pubmote.com/simulator/releases/<tag>/` |

A comment on the pull request links to the preview and to the comparison, and so do the notes of a release. The
preview of a pull request only has its newest version. It goes away at the next push to `master` after the pull
request is closed, or within a day. That of a release stays as it is.

- The first workflow has no rights to write, also for pull requests from forks. The second only runs code from the
  default branch, checks to which pull request or tag the result belongs, and copies static files.
- The page of the web tool shares the same site. Both workflows wait for each other and keep the files of the other.
- Rebuilding an old release by hand works for tags from `v0.13.0` on.
