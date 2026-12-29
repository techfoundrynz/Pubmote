# Tests of the base area

The C++ firmware has no tests for this area. All of these are new.

"hal" is `crates/hal/tests`, "tools" is `tests/tools`.

| Rust test | What it checks |
| --- | --- |
| hal `adc.rs`: `millivolts_as_in_esp_idf` | All 4096 raw values for 9 calibrations of both units. `golden/base/adc_curve.txt` comes from ESP-IDF's code, see `tools/adc_curve_golden.c` |
| hal `coredump_format.rs`, 4 tests | The dump is the one that Espressif's tools read, tasks that do not fit are left out, damaged and empty partitions are told apart, the summary names the task |
| hal `exec.rs`, 6 tests | Tick rounding of `delay_ticks`, `Periodic` after a late round, channels and timeouts on the test clock, the real executors on a computer, a deadlock is reported, many tasks can wait for an executor that has not started |
| hal `log_and_watchdog.rs`, 6 tests | Order, wrap-around and dropped lines of the log buffer, the last line of a block, when the hardware watchdog is fed |
| hal `psram_timing.rs`, 2 tests | The setting for octal PSRAM for all 16,384 results of the measurement. `golden/base/psram_timing.txt` comes from ESP-IDF's code, see `tools/psram_timing_golden.c`. Also the text of the log line |
| services `power_management_test.rs`: `without_a_wake_source_it_still_sleeps` | Deep sleep without a wake source, as in C++ |
| tools `test_build.py`, 4 tests | The partition table is equal to the C++ one byte for byte. The bootloader files have the size of the C++ ones in each segment, and each board gets the right one |
| tools `check_coredump.py` (by hand) | `esp-coredump` 1.18.1 and GDB 17.1 read the golden dump |
| tools `boot_qemu.py` (by hand) | Boots a packed avaspark image. `--expect` gives a line that must be in the log, `--send` a console command. Both can be repeated |

The flash and OTA tests in `hal/tests/flash.rs` belong to the store area.

Not covered on a computer: everything in `crates/hal/src/esp`. Only QEMU and a remote run that code. See the end of
[../areas/base.md](../areas/base.md).
