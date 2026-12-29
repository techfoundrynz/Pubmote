# Display, touch and UI loop

## Where things are

| Code | C++ |
| --- | --- |
| `hal/src/{esp,host}/lcd.rs` | `spi_master` and `esp_lcd` panel IO |
| `drivers/src/{panel,sh8601,gc9a01}.rs` | `display/panel.cpp`, `display/{gc9a01,sh8601}`, `components/esp_lcd_{gc9a01,sh8601}` |
| `drivers/src/{touch,cst816s,ft5x06,cst9217}.rs` | `components/esp_lcd_touch_*` |
| `screens/src/display/{chunks,page_cache,ui_loop,event_loop,perf}.rs` | `components/slint/src/slint-esp.cpp`, `page_cache.h` |
| `screens/src/display/{panel,touch,slint_display}.rs` | `display/panel.cpp` (brightness, lock), `slint_display.cpp` |

## Tasks

| Task | Executor | Starts | Job |
| --- | --- | --- | --- |
| `slint_display::panel_task` | `System` | `display_prepare`, after the I2C bus | Resets and starts the panel, gives it to the UI, then starts and reads the touch controller for ever |
| `slint_display::ui_task` | `Ui` (not `Send`) | `display_init` | The Slint event loop. Owns the panel |
| `slint_display::stick_navigation_task` | `Control` | `display_init` | `slint_input_task`: moves the focus with the stick every 30 ms, and the FPS overlay |

- `display_init().await` ends with the first frame on the panel, or panics after 5 s.
- `display_set_bl_level` and `display_set_hbm` return at once. `display_off().await` waits up to 1 s for the UI loop.
- A frame blocks the `Ui` executor while it waits for the DMA. Nothing else runs there.
- `perf::measure_full_frame().await` repaints the whole panel and returns the times, for the self-test.

## Intentional differences

- No panel lock. The UI loop owns the panel and sends brightness, high brightness mode and sleep between two frames. Several changes during
  one frame become one command; the last state is the same.
- The type system replaces the "in flight" checks of the chunk buffers: the bus owns a buffer until its transfer has ended.
- The touch controller is read by its own task on core 0, not between frames. While a finger is down, moves that pile up during a frame become
  one; a press or release never gets lost, and each gets its own round of the loop. An idle UI is not woken by empty reports.
- The window is created while the panel starts, and the touch controller starts while the UI draws. In C++ both wait for each other. A touch
  controller that does not answer still restarts the remote.
- The page snapshots are drawn before the wait for the panel, and the callback for the first frame comes after the frame.
- The colour slider computes a colour once per column. It differs from C++ by at most 1 of 255.
- The panel ID, which is only for the log, is read at 10 MHz. ESP-IDF adds dummy bits to read at 80 MHz; `esp-hal` does not.
- "copy" in the performance log is always 0. In C++ it was the byte swap, which already had nothing to do.
- `display_deinit`, `ui_navigation_prepare_shutdown` and `ui_navigation_shutdown` are gone. Nothing calls them in C++.
- SPI2 uses DMA channel 0.

## Screen rotation

A new rotation applies at once, from the settings page (as soon as it is picked, before saving), the console or Bluetooth. `UiLoop::apply_rotation` does it between two frames:

- The page snapshots of the old rotation are thrown away, also in the middle of a page change. The rest of that change is drawn with
  new ones.
- The next frame repaints the whole panel. The first change after it does so once more, because the renderer has forgotten its items. Then
  only changes are drawn again.
- Touch positions turn with the picture. **A finger that is down during the change presses nothing** and is ignored until it is lifted: it would
  be on another place of the picture.
- On a panel that is not square, 90° and 270° swap width and height of the window (`rotated_size`), so the pages are laid out for
  502 x 410 pixels. C++ keeps 410 x 502 there. The picture then does not fit the panel, and touches do not fit the picture. Games ask for the size
  when they start, so a game that runs during the change keeps the old one.

The tests compare every pixel of the fake panel after a change with that after a start in the same rotation, on square and rectangular boards.

## Bugs in the C++ firmware

1. A new screen rotation only shows after a restart, since the renderer writes big endian pixels (29664f61, #352):
   `slint_esp_set_rotation` only knows the two other pixel types. Fixed, see above.
2. `run_event_loop` ends by deleting its own task, so the cleanup after it never runs.
3. The CST9217 driver reports the old contact again after a failed read. No board uses it. Ported.
4. No touch driver implements sleep, so the controller stays awake in deep sleep. The log says "Sleep mode not supported!" each time.
   The GC9A01 driver has no sleep command either. Ported.
5. `app_lcd_init` reports success even if a panel driver could not be installed. Here the start fails.
6. The GC9A01 bus runs at 80 MHz. The header says 20 MHz, but nothing uses that value. Ported with 80 MHz.
7. `tests/dma/dma_accumulator_test.cpp` does not compile any more.

## Checked on a PC only. A remote has to show

- QSPI and SPI transfers with `esp-hal`: header phases, 80 MHz through the GPIO matrix, the chip select of the GC9A01, chunks without gaps.
- That the interrupt at the end of a transfer still comes in time during flash writes and with Wi-Fi.
- Frame rate against C++, and the brightness curve.
- The touch interrupt of each controller.
- The stack of the `Ui` executor (32 KB) with the deepest screens.
- That a page slide does not tear.
