# Installable games

The games on the remote are Lua files in `fs/games`: Tetris, Flappy Penguin and Whack-a-Baguette. You can write your
own and install it without building the firmware. On the remote, they are under **Menu > About**, five taps on the
version, **Arcade**.

- [Play and develop on a computer](#play-and-develop-on-a-computer)
- [Install](#install)
- [Writing a game](#writing-a-game)
- [Functions](#functions)
- [The canvas](#the-canvas)
- [Limits](#limits)
- [In the code](#in-the-code)

## Play and develop on a computer

You need Python 3.11 or later with Tk, which comes with the installer for Windows.

```sh
python -m pip install -r fs/games/requirements-dev.txt
python scripts/play_game.py whack
```

The name is `tetris`, `flappy`, `whack`, or the path of your file. `--size 600` makes the window larger. The game
starts again when you save the file. Below it you see the memory of Lua and the number of drawing commands.

| Key | Does |
| --- | --- |
| Enter, Space | The button |
| Arrows | The stick |
| Mouse | Touch and swipe |
| R, P, Escape | Start again, pause, close |

- **Tetris**: swipe down in the middle to drop, up to hold, tap to turn.
- **Whack**: turn on the analog stick, choose a hole with the slider, and hit with Space.
- **Flappy**: button, stick or touch.

This preview is not the remote. It uses Lua 5.4 with larger numbers, draws a little differently, and shows sound and
vibration as text. The [simulator](simulator.md#games) runs games with the Lua of the firmware, and also starts them
again when you save. Speed only shows on a remote.

Only run games that you trust: the preview does not lock them in safely.

Tests: `python -m unittest discover -s tests -p "test_games.py"`, and `cargo test -p pm-lua` in `firmware`.

## Install

### With the web tool or a build

The `.zip` of each version has `littlefs.bin` with all games of `fs/games`. The web tool writes it with the
firmware. **This replaces all files on the remote's file system, also your own games.** High scores and settings
stay, unless you choose "Erase flash".

An [update over the air](ota.md) only changes the firmware, not the games.

To make this file yourself, get [mklittlefs](development.md#tools), then:

```sh
python scripts/install_game.py --build-fs build/littlefs.bin fs/games/tetris.lua mygame.lua
python -m esptool --chip esp32s3 --port <port> write-flash 0xDF0000 build/littlefs.bin
```

`0xDF0000` is the place of `littlefs` in `firmware/partitions.csv`. It has 2 MiB.

### One game over USB

> [!NOTE]
> This is experimental. It failed with older firmware, and has not been tried on a remote with this one. If it fails, the installed games
> stay as they are.

Close other programs that use the port, then:

```sh
python scripts/install_game.py --port <port> mygame.lua
python scripts/install_game.py --port <port> --remove mygame
```

Open the Arcade again to see the change. A game that runs changes at its next start. A high score stays when you
remove a game.

If the file system was never used, add `--format`. **It deletes everything on it.** The remote never does that by
itself.

The game goes over in small parts, with its size and a SHA-256 checksum. The remote writes it to another file and
only replaces the old game when all of it is right. The checksum finds errors. It does not tell who wrote the game.

## Writing a game

A game is one Lua file in UTF-8. Its first line describes it:

```lua
-- pubmote-game {"api":1,"id":"example","title":"Example","version":"1.0.0"}
```

It must have these four functions:

```lua
function init(best_score, kept) end
function update(dt, joystick_x, joystick_y, joystick_supported) end
function event(kind, x, y) end
function draw() end
```

- **`init`** runs once. Load textures here. `kept` is the last number of `game.keep`, or 0.
- **`update`** runs about 30 times per second. `dt` is the time since the last call in seconds. After a gap of more
  than 0.25 seconds it is 0.033.
- **`event`** gets input: 0 button, 1 up, 2 down, 3 left, 4 right, 5 finger down, 6 finger up, 7 finger moved. `x`
  and `y` are the place of the finger.
- **`draw`** draws the whole picture. It runs after `update` and `event`, unless they return `false`. Do that when
  nothing has changed: it saves a lot of time.

Places and sizes go from 0 to 100 across the display, for both directions. Panels can be round, so keep the corners
empty. Use ASCII for texts: other characters may be missing in the font. Put the Exit button where it fits with
`game.exit`.

The button acts at once, not after a wait for a second press. To leave a game: press once, then press and hold for
0.4 seconds.

## Functions

| Function | |
| --- | --- |
| `game.rect(x, y, width, height, rgb, radius, border_width, border_rgb, alpha)` | A rectangle. All after `rgb` can be left out. `alpha` is 0 to 255 |
| `game.text(x, y, width, text, rgb, font_size, height, monospace, bold)` | Centred text. `height` is 8 if left out, 0 for the height of the text. With `width` 0, it starts at `x`. `font_size` is for a panel of 240 pixels |
| `game.texture(id, width, height, data)` | Loads a picture: RGBA, compressed with zlib, in Base64. Only outside of `draw` |
| `game.sprite(id, x, y, width, height, tint)` | Draws a texture. `tint` colours it and can be left out |
| `game.column(x, y, width, height, spacing, bottom_padding, rows)` | Rows of text, one below the other. A row is `{text, font, rgb, mono, bold, height, cells, cell_size, wrap}`. `cells` is a grid of 4x4 colours |
| `game.exit(x, y, width, height)` | The Exit button |
| `game.tone(hertz, milliseconds)` | A tone |
| `game.sequence({{hertz, milliseconds}, ...}, repeat)` | Music |
| `game.haptic(pattern)` | Vibration: 0 single, 1 double, 2 triple click, 3 soft bump, 4 soft buzz, 5 strong buzz |
| `game.save_score(score)` | Keeps the best score. It is saved when the game ends |
| `game.keep(number)` | Keeps a whole number from 0, for example settings. It is saved when the game ends |
| `game.repeat_input(delay_ms, interval_ms)` | In `init`: repeats down, left and right while the stick is held. Up never repeats. An interval of 0 turns it off |
| `game.random(limit)` | A number from 0 to `limit - 1` |
| `game.screen()` | Width, height, square or not, has a stick, has a button |

`rect`, `text`, `sprite`, `column` and `exit` only work in `draw`. There is no sound if the start-up sound is turned
off in the settings, and no vibration if **UI haptics** is.

Of Lua there are the base functions, `math`, `string` and `table`. There are no files, no network, no `require`, and
no `load`, `pcall`, `setmetatable`, `print` or `collectgarbage`. Numbers have 32 bits.

## The canvas

`rect` and `sprite` are for scenes with few parts. For more, a game can draw into a picture of 240x240 pixels:
`game.canvas()` in `init` creates it. In `draw`, draw all of it again and then show it once with `game.show`, for
example `game.show(0, 0, 100, 100)`. Places and sizes on the canvas are in pixels, and colours are RGB like above. The
preview on a computer has no canvas, the [simulator](simulator.md#games) does.

| Function | |
| --- | --- |
| `game.canvas()` | Creates the canvas. Not in `draw` |
| `game.show(x, y, width, height)` | Shows the canvas on this part of the display, like a sprite |
| `game.fill(x, y, width, height, rgb)` | A rectangle |
| `game.line(x0, y0, x1, y1, rgb)` | A line |
| `game.triangle(x0, y0, x1, y1, x2, y2, rgb)` | A triangle |
| `game.ellipse(x, y, radius_x, radius_y, rgb)` | An ellipse around `x`, `y` |
| `game.picture(id, x, y, scale, tint, from_x, from_y, width, height)` | A texture or a part of it. All after `y` can be left out. Pixels are drawn or not, without half transparent ones |

## Limits

| | At most |
| --- | --- |
| File | 256 KiB, without NUL |
| First line | 254 bytes |
| `id` | 23 small letters, digits, `_` or `-` |
| `title`, `version` | 47 and 23 bytes |
| Games in the menu | 12 |
| Memory of Lua | 512 KiB |
| Textures | 16, together 256 KiB, each 256x256 and 32 KiB of Base64 |
| Drawing commands for each picture | 512 |
| Text | 96 bytes, size 8 to 28 |
| Rows of a column | 16 |
| Time | 20 ms for each call, 100 ms with a canvas, 1 second for `init`, and always 200,000 steps of Lua |
| Coordinates | -200 to 300 |
| Tone | 4000 Hz, 1 second |
| Music | 128 notes |
| `game.random` | 1,000,000 |
| Score | 1,000,000,000 |
| Nested calls | They stop with `C stack overflow` when the stack is nearly full. 20 nested functions always work |
| Parts of a search pattern | 100 |
| Repeat of the stick | delay up to 1 second, interval 30 ms to 1 second |

A game that breaks a limit stops with a message. The firmware goes on.

## In the code

| Part | File in `firmware` |
| --- | --- |
| Functions for games | `crates/screens/src/screens/game_api.rs` |
| Canvas | `crates/screens/src/screens/game_canvas.rs` |
| Start, input, end | `crates/screens/src/screens/game_screen.rs` |
| Drawing | `slint/ui/game.slint` |
| Lua and its limits | `crates/lua` |
| Files, installing | `crates/storage/src/game_store.rs`, `crates/services/src/game_store.rs` |

The background of Whack is packed into the game as textures. After a change of the pictures in `fs/games/assets`,
run `python scripts/pack_game_assets.py`. It needs
[Slint viewer](https://github.com/slint-ui/slint/releases/tag/v1.18.1) 1.18.1, in PATH or with its path in
`SLINT_VIEWER`.
