# Render performance

How a frame gets onto the panel, how fast that is, how to measure it, and what was tried. The code is in
`firmware/crates/screens/src/display`.

The older firmware had the same design in C++. The full reports of those measurements are in this file at tag `v0.12.1`.

## How a frame is drawn

On the ESP32-S3 there is no frame buffer. A full picture of 466x466 pixels needs 434 KB, which only fits into PSRAM,
and PSRAM is too slow to draw into.

1. Slint finds out which areas have changed: at most three rectangles, rounded to even pixels because the panels
   need that.
2. It draws them line by line, from top to bottom, straight in the byte order of the panel (RGB565, big endian).
3. The lines go into one of three buffers in internal DMA memory (`chunks.rs`), one for each rectangle. A buffer has
   1/30 of the height of the panel: 14 lines and 13,048 bytes at 466x466. Lines are packed at the width of the
   rectangle, so a narrow one gets more lines into a buffer.
4. As soon as a buffer is full or a rectangle has ended, and the bus is free, DMA sends it to the panel
   (`hal/src/esp/lcd.rs`). Meanwhile the next lines are drawn into another buffer. One
   transfer runs at a time. An interrupt wakes the UI at once when it ends.
5. The loop (`ui_loop.rs`) aims at 60 frames per second. After a frame that took too long, it pauses for 1 ms only
   if nothing else has run on this core meanwhile, so that the watchdog is fed.

**Slides between pages** (`page_cache.rs`). Drawing two moving pages in each frame is too slow. So both are drawn
once into pictures in PSRAM, and each frame of the slide is put together from them, line by line.

- Only for slides to the side, and for the menu over the stats page. While a finger drags the menu, and after it lets go,
  the menu is drawn the ordinary way, because drawing the pictures would stop it for a moment.
- The two pictures take 868,624 bytes at 466x466, and 823,280 at 410x502. Dialogs, games and long operations free
  the memory. If there is not enough, slides are drawn the ordinary way.
- Drawing the pictures takes about 60 ms. The clock of the animations stands still meanwhile, so the slide does not
  start with a jump.
- The page that comes in is drawn again every 30 ms, so its values stay live. The page that leaves stands still, and so
  does the stats page when it comes in: during a ride it changes all the time, and drawing it takes two frames.
- Between slides, small changes are also copied into the picture of the page, so the next slide can start at once.
  If more than half of the screen changes, that costs more than it saves, and the page is drawn again at the next
  slide.
- Nothing is copied while a page moves under a finger or on its way. When it has come to rest, the screen is drawn once
  more, for a new picture.
- The picture of the menu is kept for the way back, so that slide does not wait for a drawing. It is only used if the
  menu still looks the same (`MenuLook`). **A new value on the menu page must be added there**, or the slide shows the old
  one. When the menu leaves, the focus mark and the pressed look are taken out of its picture first.
- A turn of the screen, or a new touch during the slide, ends it, and the ordinary drawing takes over.

## Numbers

Version 0.13.0 on a Pingumote (466x466), from the self-test image:

| | Time |
| --- | ---: |
| Full redraw | 33.4 ms |
| - layout, before the first line | 3.5 ms |
| - drawing the lines | 28.1 ms |
| - waiting for the panel | 0.5 ms |
| Sending 466x466 pixels, without drawing | about 11 ms |

So drawing is the limit, not the bus. Small changes are what makes a page smooth: keep the changed area small.

Delivered frames per second. Those of version 0.13.3 come from the same remote:

| | 0.13.3 | Older firmware |
| --- | ---: | ---: |
| Statistics page, 30 readings per second | 30, all drawn | |
| Statistics page, values change as fast as possible | 85 | 57 to 58 (0.9.18) |
| Scrolling the menu | 52 | 48.7 (0.10.4) |
| Slide between two pages | 55 to 57 | 48 to 52 (0.11.7) |

## Measuring

```sh
python firmware/tools/build.py --perf-log <board>   # or --fps, or both
```

Release images have neither. Measure with the same page, board and movement, more than once, and change one thing at
a time. A page on which nothing moves draws no frames.

**`--fps`** shows on the screen how many frames per second really came out, over at least one second. Below are the
times of the last frame for layout, drawing and waiting, and the part of the screen that was drawn. With this
overlay, slides between pages do not use the pictures in PSRAM. To measure slides, use `--perf-log` alone.

**`--perf-log`** writes the average of 60 frames to the log:

```text
HEAP internal=... largest=... psram=...
Slint [60f avg]: ... us/frame (... fps) = prepare ... + render ... + copy 0 + wait ... + other ... | dirty ...% (peak ...%) in ... rects, ... lines, ... drawcalls costing ... us
```

| Value | Meaning |
| --- | --- |
| `internal`, `largest`, `psram` | Free internal memory, its largest block, free PSRAM, in bytes |
| `us/frame` | Work for one frame. The `fps` behind it is what that work alone would allow, not what came out |
| `prepare` | Until the first line: which items are visible, layout, size of texts |
| `render` | Drawing the lines, or putting them together during a slide |
| `copy` | Always 0. Scripts that read the line expect it |
| `wait` | Waiting for the panel, because all buffers were full or at the end of the frame |
| `other` | The rest, with the time to start the transfers |
| `dirty`, `peak`, `rects` | Part of the screen that was drawn, the largest one, and the number of rectangles |
| `lines` | Lines drawn. Rectangles next to each other count twice |
| `drawcalls` | Transfers to the panel, and what starting them cost |

The code is in `perf.rs`. The self-test image also measures one full redraw, see [Hardware tests](hardware-tests.md).

## With a framebuffer, for faster chips

`framebuffer = true` in the board file selects a second renderer (`frames.rs`). It is made for chips with faster PSRAM,
such as the ESP32-S31. **No board uses it yet**: Pubmote does not support that chip so far. It has only run on a
computer, never on a remote, so there are no numbers.

1. Slint draws each line into internal RAM, and it is copied into the *canvas*, a full picture in PSRAM.
2. The changed parts are copied into one of two *frames*, also in PSRAM. A frame has stripes of 16 lines, and only
   changed stripes are copied and sent.
3. A task on its own executor, `Display`, waits for the TE signal and sends the frame. Meanwhile the UI draws the next
   one. If both frames are still waiting, the UI waits too, so it draws at most one picture per refresh.
4. Slides between pages are put together directly in a frame.

Most panels have an output called TE (tearing effect). It gives a pulse each time the panel starts to show the next
picture. With `te` in the board file, no picture should tear, as long as the panel takes a frame faster than it shows
one. If the signal stays away for 50 ms, frames are sent without it, and the next try is 10 s later. Without `te`,
frames are sent at once.

It needs 1,329,032 bytes of PSRAM at 466x466, besides the pictures for slides. On the ESP32-S3 it would run, but slowly:
see "A frame buffer in PSRAM" [below](#what-did-not-help). A flash write there also stops the PSRAM, so a frame that
is being sent at that time may be damaged. Use it only to try the renderer out.

## What did not help

Measured with the older firmware. The design is the same, so think twice before you try one of these again.

| Idea | Result |
| --- | --- |
| A frame buffer in PSRAM | 18 -> 10 FPS |
| Other DMA buffers than three of 14 lines | 18, 20 or 24 lines: at most +0.3 FPS. Four or five buffers: 0.5 FPS less |
| Smaller DMA buffers (6 to 12 lines) | +0.2 to +1.3 FPS, but picture errors were reported and never explained |
| Constants in PSRAM too, not only code | +0.12 FPS for 3 MB |
| PSRAM at 120 MHz | Random crashes. Espressif calls it experimental |
| Flash at 120 MHz | Does not work together with octal PSRAM |
| Font tables in PSRAM and not in flash | No gain |
| 64 KB data cache | Takes 32 KB of internal memory from the heap |
| One large rectangle for several changes | Changed area from 20.5 to 29 %, slower |
| Many small rectangles around an arc | No gain: each costs a transfer |
| Finding the pixels of an arc by its angles | Slower |
| Time stamps for each line, to measure better | 0.8 ms per frame. That is why `render` is computed from the rest |
| Highest optimisation level for the core of Slint | Slightly slower, and 59 KB more |

**What costs most in the menu is text**: without it, scrolling went from 38.8 to 55.4 FPS before the text caches
existed. The fade under the header costs 3.2 FPS and was kept, because it looks better.

What did help is in the table of [Design choices](design-choices.md#optimisations-and-what-they-gave).
