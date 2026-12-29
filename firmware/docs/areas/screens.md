# Screens and games

Files: `screens/src/screens/{stats,menu,settings,boards,pairing,about,extras,games,game}_screen.rs`, `game_api.rs` (the functions
a game can call), `ui_access.rs` (short forms), and the crate `lua`.

## The Lua interpreter is C

- Games run on the original Lua 5.5.0 source, copied unchanged from the `espressif/lua` component (`crates/lua/vendor`).
  Together with the radio blobs this is the only C in the firmware. `crates/lua/c/shim.c` has 100 more lines.
- Pure Rust interpreters were checked on 2026-12-28: `luars` 0.26.3, `rust-lua` 2.1.0, `luna-core` 4.0.3, `lualift` 0.0.1.
  All of them use 64-bit integers and floats. The firmware has 32-bit ones (`LUA_32BITS`), so integer overflow, number texts and
  random sequences would change in installed games. None of them has the same memory accounting, so the 256 KB limit would mean something
  else, and their error texts differ. The first and the third also need `std`.
- A translation of the 20,000 lines of C to Rust would be `unsafe` all over and could not be updated any more. That is worse than the C.
- `crates/lua/src/vm.rs` is a small safe interface. Lua reports errors with `longjmp`, which must not jump over Rust functions. A Rust
  function therefore returns its failure, and the C shim raises the error.
- Lua gets everything it needs from a C library from Rust: number formats, `strtof`, string functions, math, `setjmp`. The same code runs on
  a PC and on the remote. The C library of the toolchain is not used: its `errno` is thread-local, and esp-rtos needs that register.
- `setjmp`/`longjmp` are the Tensilica assembly code of newlib, with ESP-IDF's change that keeps interrupts off while the register windows
  are reset (`jump.rs`).
- Building the firmware needs `xtensa-esp32s3-elf-gcc`, which the Rust target needs for linking anyway. Tests on a PC need a C compiler.

## Differences to the C++ firmware

- Math functions of games come from the `libm` crate. Compared with picolibc, 0 to 20 % of the results differ in the last bit, never by more
  (`crates/lua/tests/picolibc.rs`). `floor`, `ceil`, `sqrt`, `fmod` and `exp` were equal in all 400 samples each.
- Looking up a callback (`draw`, `update`, ...) can run out of memory. C++ would abort and restart the remote; now the game stops with
  "not enough memory".
- `math.random` starts from the hardware random number, not from the time and an address. Both are different at each start.
- Texts with invalid UTF-8 show replacement characters. C++ passed them to Slint unchecked.
- The texture decoder keeps its 11 KB of state on the heap, not on the stack.
- Radio and flash work of a screen is an async block. It runs on the `System` executor, flash work on `Worker`. The order of the
  steps is the one of the C++ code.
- Pairing data is written in the background, so deleting or choosing a board no longer waits for the flash.
- Stats: the receiver only stores the values and posts an event. The texts are made on the `Ui` executor, and a text that did not
  change is not set again. An update that arrives while one waits is dropped, as before. No update allocates an event.
- Number formats (`cformat.rs`) are in `core`, because Lua and the screens both need them.
- Notes of a melody are copied by the buzzer. A game no longer has to keep them alive.
- The score is passed to the exit work by value, and a script that fails its check is freed at once.

## Bugs in the C++ firmware

- `column` keeps the pointer to a label's text after the value left the Lua stack. If the label is a number, Lua may free the converted
  text while it reads the next labels. The Rust version copies the text.
- After "Pair New Board" the dialog buttons keep the pairing actions. If the radio switch fails, the Boards screen stays open, and "Delete" of a board
  then starts ESP-NOW pairing instead. Ported as it is.
- Boards: a tap on "Delete" replaces the pending index at once, but the dialog text only with the next UI event. Harmless, ported.

## Not checked

- Nothing of this has run on a remote. The Lua crate runs on an emulated ESP32-S3 (`firmware/tests/tools/lua_xtensa`), but with one task and no
  interrupts, so `longjmp` together with task switches needs a device.
- Frame rate of the games, sound, haptics and touch.
- The heap of the firmware is now TLSF, as in ESP-IDF. Lua makes many small blocks, so this matters for the frame rate of games.
- About 200 nested calls through C functions (`string.gsub` with a callback that calls it again) come close to the end of the 32 KB stack of the
  UI. Same as in C++.
