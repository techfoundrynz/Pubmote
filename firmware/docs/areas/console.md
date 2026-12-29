# Console, settings protocol, diagnostics and self-test

## Where things are

| Code | C |
| --- | --- |
| `hal/src/{esp,host}/console.rs` | USB Serial/JTAG and UART0 drivers of ESP-IDF |
| `core/src/{line_editor,command_line}.rs` | `components/console` (linenoise, `split_argv.c`, `commands.c`) |
| `core/src/json.rs` | cJSON, as far as the settings use it |
| `core/src/log_ring.rs`, `services/src/diagnostic_log.rs` | `modules/support/src/{log_ring,diagnostic_log}.c` |
| `services/src/console.rs` | `console.c`, `orchestrator.c` |
| `settings/src/schema.rs`, `services/src/settings_console.rs` | `settings_api.c`, `settings_console.c` |
| `services/src/restart.rs` | new, see below |
| `control/src/test_mode.rs`, `services/src/mem_debug.rs` | same names |
| `app/src/selftest.rs` | new |

## Tasks

`console_task` runs on `System` for ever. It waits for the splash screen and for a computer, runs the prompt, and stops it when the cable is
gone for 4 polls of 250 ms. Commands run inside it, one after the other. Work with flash goes to `Worker` with `exec::on_worker`.
A command must never run on `Worker` as a whole and wait for another `Worker` job: that job could not start.

## Intentional differences

- The console needs no driver installation, so "Console waiting for memory" and its retries (#421) are gone.
- The replies "Out of memory" and "Unable to allocate settings response" are gone. JSON is written straight into a `String`. When there is no memory
  for it, the remote restarts; C++ sent the error and went on. The largest reply is far below the free PSRAM.
- `settings_apply_json` is async. The order of the writes is as in C.
- `settings_device_changed` tells the UI about a change. In C the settings code called the UI.
- After new paired boards, the reconnect goes on after the reply. In C the reply came after it. `firmware_tool` matches replies by `kind` and
  `id` and then reads the values again, which are already the new ones.
- `restart_remote` is the one way to restart. It waits for unsaved settings, 2 s at most. A factory reset does not use it.
- Output is dropped when the computer takes nothing for 50 ms, or when there is none. The text of a command waits until earlier log lines
  are out, so they cannot mix.
- `build_date` is UTC. `SOURCE_DATE_EPOCH` fixes it for a repeatable build.

## Bugs in the C++ firmware

1. ESP-IDF: the hint of a command is freed after it is shown, although it still belongs to the command. A smart terminal then reads freed
   memory. Not ported.
2. ESP-IDF: registering `help` twice leaks its argument table. Not ported.
3. On USB, the terminal is asked for its abilities before the USB input works. So every USB terminal gets the simple mode, after a wait of
   500 ms, and the answer of a smart terminal ends up in front of the first command. Ported, because another mode would change what `firmware_tool` receives.
4. ESP-IDF: `sanitize` drops every byte that is not ASCII in the simple mode of `linenoise`. Ported.
5. ESP-IDF drops USB input when its 256 byte buffer is full. Here the computer waits.
6. cJSON: after a bad `\u`, half of a following escaped backslash can be skipped, so the string ends elsewhere. Ported.

## Self-test

Build it with `python firmware/tools/build.py --selftest <board>`. [HARDWARE_TESTS.md](../HARDWARE_TESTS.md) tells how to use it. The remote boots as usual, but the tasks of the board link never start, so
it cannot send control packets. The normal image contains no code of the self-test. Five seconds after the splash screen, when a computer is connected, all checks run once.

| Command | |
| --- | --- |
| `selftest` | All checks that need no restart |
| `selftest stick imu` | Only these |
| `selftest list` | What there is |
| `selftest results` | The result lines of the last run |
| `selftest sleep`, `selftest watchdog`, `selftest crash` | Restart the remote. The check `boot` of the next start says whether it came back for the right reason |

Every check ends with a line `selftest <number> <name> PASS|FAIL|SKIP <ms> ms <text>`, and the run with `selftest DONE`.

- Vibration, sound and light: PASS only means that the commands went out. A person has to feel, hear and see them.
- The touch check shows the display test page, so its colours can be judged at the same time.
- The PSRAM check fills most of the free PSRAM and leaves 1 MB. It also compares the code that the processor sees with the image in flash. It fails
  if the tuning of octal PSRAM fell back to a default, or if the code does not run from PSRAM on a board that needs it.
- The storage check writes in the NVS namespace `selftest` and removes its values. The empty namespace itself stays.
- The drivers of the radio run, so the checks can start them. ESP-NOW only listens, Bluetooth and Wi-Fi only scan. A scan sends requests for names, as
  every phone does.
- Do not use the pages for Wi-Fi, updates and pairing in this image: they wait for tasks that do not run.

## Gaps

- Colour bars are full-screen colours, one after the other.

## Checked on a PC only. A remote has to show

- Everything about the USB and UART ports: speed, long pastes, unplugging during output, and the output of a crash.
- That `firmware_tool` works with the remote in a browser.
- The whole self-test.
