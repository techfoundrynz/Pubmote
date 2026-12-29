# Tests of the console area

"services", "app" and "core" are `crates/services/tests`, `crates/app/tests` and `crates/core/tests`.

| Id | Old test | Rust test | Notes |
| --- | --- | --- | --- |
| console.1 | `tests/console_boot_test.cpp` | services `console.rs`: `starts_once_and_only_after_the_splash_screen` | `console_task` replaces the orchestrator task. Same waits of 20 ms, one start |
| console.2 | `tests/settings_console_test.c` | services `settings_console.rs`, 7 tests | See the rows below. NVS, the settings state and the input record are the real modules here, not stubs |
| console.3, .4 | test_allocation_failures | none | JSON is written straight into a `String`; there is no tree whose parts can fail. The global allocator restarts the remote when there is no memory, so a partial reply cannot be sent |
| console.5 to .7 | test_input_record | `pins_and_calibration_are_one_record` | |
| console.8 | test_calibration_needed | `calibration_needed` | |
| console.9 to .11 | test_records_and_pairing | `records_and_pairing` | |
| console.12 | test_device_preferences | `device_preferences`, `two_changes_before_the_ui_looks_count_as_one` | The check of the UI callback became a check of `settings_device_changed` |
| console.13 | main | `accepts_and_rejects`, and `crates/services/examples/settings_console.rs` for the tests of `firmware_tool` | A NULL argument cannot be written in Rust |
| console.14 | `tests/radio/diagnostic_test.c` | services `diagnostic_log.rs`: `capture_and_failure_paths` | A mutex cannot fail to exist, and the log output has no return value, so those two checks are gone |

## New tests

| Rust test | What it checks |
| --- | --- |
| services `settings_console.rs`: `replies_match_the_c_firmware` | Not in a run for avaspark, which has no IMU. 472 commands: reply, exit code, UI refresh, timer reset and all values are the same as in the compiled C code (`tests/tools/gen_settings_golden.sh`) |
| services `console_real_clock.rs`: `pins_change_through_the_console` | A patch with every kind of value, on real executor threads. A command that waits for `Worker` while it blocks `Worker` hangs here |
| services `restart.rs`, 2 tests, and `console.rs`: `a_restart_waits_for_the_paired_boards` | No restart loses a pairing that was just saved, and a write that hangs delays it by 2 s at most |
| services `console.rs`, 8 other tests | Banner, terminal probe, UART and USB start and stop (#421, #422), all commands |
| app `selftest.rs`, 10 tests | Every check of the self-test ends in time and leaves the user's settings alone. Nothing is sent: no ESP-NOW packet, and no command to connect in the packets that reach the Bluetooth controller. A board that advertises is in range |
| services `diagnostic_log.rs`: `ring_drops_whole_lines` | The ring on its own |
| core `json.rs` | Parser and writer against cJSON 1.7.19 (`tests/tools/gen_json_golden.c`) |
| core `console_sessions.rs` | Line editor, history, completion, argument splitting and `help` against the console component of ESP-IDF 6.1 (`tests/tools/gen_console_golden.sh`) |

## The tests of `firmware_tool`

`SETTINGS_CONSOLE_TEST_BIN` can point to `crates/services/examples/settings_console.rs`. The whole suite then uses the replies of the Rust code.
Last run on 2026-12-29 with the crates in their present places: 61 of 61 tests passed. `vite.config.ts` was replaced by an empty configuration,
because its React plugin was not installed.

## Generators

They need WSL with gcc, and are not part of the build. One run also compared 450124 random JSON texts with cJSON.
