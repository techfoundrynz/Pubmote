# Slint

The pages are written in [Slint](https://slint.dev). The files are in `firmware/slint`: `app-window.slint` is the
root, and `ui/` has a file for each page and each part. The crate `pm-ui` (`firmware/crates/ui`) compiles them into
the firmware. The simulator and the browser preview use the same files.

- [Our fork](#our-fork)
- [Features and memory](#features-and-memory)
- [Fonts](#fonts)
- [Writing pages](#writing-pages)
- [Tests](#tests)

For the live preview in VS Code, a build with a local checkout of Slint, and a new release of the fork, see
[Development](development.md#live-preview-of-the-pages). How a frame gets onto the panel is in
[Render performance](render-performance.md).

## Our fork

We use [techfoundrynz/slint](https://github.com/techfoundrynz/slint), at the tag in `firmware/Cargo.toml`. It is a
release of Slint with a few changes to the software renderer and the compiler. Most of them make drawing faster on a
small chip.

| Change | Why |
| --- | --- |
| Arcs: `arc-center-x`, `arc-center-y`, `arc-radius`, `arc-start-angle` and `arc-sweep-angle` of `Path` | A ring is computed for each line, with no memory for a mask. Lines in its empty centre are skipped |
| A changed arc repaints only the part between the old and the new end | A dial is most of the screen |
| Parts of the page that cannot reach the changed area are not visited | Visiting them costs almost as much as if they were visible |
| Caches for text, colour tables and rounded corners | See below |
| The list of visible items is kept from line to line | |
| Pictures, glyphs and filled areas are copied without general code for scaling and tiling | |
| No dithering of gradients in the byte order of our panels | The noise more than doubles the work for a pixel |
| Paths need no large buffers on the stack | They took up to 29 KB, more than the UI thread has left |
| `SLINT_FONT_PLAN` chooses the characters for each size | Large fonts take too much flash |
| A `slint-lsp` for each release | The live preview needs to know the arcs |

What each of them gave is in [Design choices](design-choices.md#optimisations-and-what-they-gave).

## Features and memory

`firmware/crates/ui/Cargo.toml` turns on:

- `renderer-software`: the software renderer.
- `software-renderer-path`: arcs and other paths.
- `software-renderer-caches`: the caches of our fork. They are off by default there.
- `libm` and `unsafe-single-threaded` on the remote, which has no operating system. Only the UI thread may call Slint.

The caches have fixed limits:

| Cache | Limit |
| --- | --- |
| Text layout | 24 texts, 8 KB |
| Finished text, as masks | 64 KB, and 16 KB for each text. Colour, opacity and position can change without a new mask |
| Colour tables for transparent areas | 8 tables, about 4.2 KB. Only for runs of 32 pixels or more, from the second time on |
| Rounded corners | 4 shapes, about 4.2 KB |

If memory runs out, the renderer goes on without the cache.

## Fonts

The remote has no font files. The compiler turns the letters into bitmaps, once for each size, and they stay in flash.
`firmware/crates/ui/build.rs` says which:

- Text sizes are 10, 11, 12, 14, 28, 48, 54 and 64 for a panel of 240 pixels. They grow with the shorter side of the
  panel.
- **Saira** has all characters up to size 28. Sizes 48 and 64 only have digits, `.`, `,`, `-` and the space. Size 54
  only has the letters of `pubmote`.
- **JetBrains Mono** has the sizes up to 28.
- **Lucide**, the icons, has size 14.

"All characters" means letters, digits and punctuation of ASCII, `●`, `…`, and what the texts in the `.slint` files use.

> [!IMPORTANT]
> A character that is not embedded leaves a gap on the remote. The compiler does not see texts that Rust sets, so use only ASCII
> there. If you need another size or character, change `build.rs`. The simulator shows the same letters as the remote, the
> browser preview does not: it draws from the font files.

How the font files were made is in `firmware/slint/fonts/README.md`.

## Writing pages

- **Sizes** come from `Theme` (`ui/theme.slint`), for example `Theme.font-12`, or are multiplied with `Theme.scale`.
  A page must work on round and on square panels.
- **Keep the changed area small.** Only changed elements are drawn again. A value that changes often should not move
  others.
- **Arcs**: use `ArcGauge` (`ui/arc-gauge.slint`). It describes the arc twice, as a path and with the `arc-`
  properties. Only our renderer knows these. A stock Slint draws the path.
- **Text is what costs most** while something scrolls. Transparent layers, shadows and fades cost too.
- **Gestures**: use `GestureArea` and `Pager`. A finger that goes back by more than 10 pixels cancels the swipe. The
  position at the release counts, also if no move came before it.
- **Every page must work with the stick alone.** See [Joystick navigation](joystick-navigation.md).
- **Vibration**: the shared controls report touches and steps of the stick to `Haptics` (`ui/haptics.slint`). A page
  only calls it for its own `TouchArea` or its own handling of keys.
- **Values and callbacks** between Rust and the pages go through the global `UiState` in `app-window.slint`. A
  callback without a handler does nothing and gives no error, but a test finds it.
- **Slides** between pages of the same row use pictures of both pages, see
  [Render performance](render-performance.md#how-a-frame-is-drawn). Dialogs, games and the page for long operations
  turn that off.

## Tests

| Test | Checks |
| --- | --- |
| `cargo test -p pm-ui` in `firmware` | Swipes, focus, keyboard and slides with the real pages, and the letters of the wordmark |
| `python -m unittest discover -s firmware/tests/tools -p "test_*.py"` | Fonts for each panel size, and that each callback has a handler |
| [Visual comparison](simulator.md) | Pictures of the pages before and after a change |
| `tests/software-renderer-cache` and the unit tests in `internal/renderers/software`, in the fork | The renderer itself |
