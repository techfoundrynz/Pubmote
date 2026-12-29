# Tests of the input area

"core" is `crates/core/tests`, "drivers" is `crates/drivers/tests`, "control" is `crates/control/tests`, "screens" is `crates/screens/tests`, "services" is `crates/services/tests`.
"golden" is `tests/golden/input`. Its files come from the C code itself: `python tests/tools/input/gen.py` compiles the C sources with
Espressif's compiler and runs them in Espressif's QEMU, so that also the last bit of each float is that of the ESP32-S3.

The ids are those of `docs/TESTS.md`.

| Id | Old test | Rust test | Notes |
| --- | --- | --- | --- |
| input.1 | haptic_lifecycle | services `input_services_test.rs`: `haptic_lifecycle` | Counts the driver calls on a fake I2C bus |
| input.2 | vehicle_alert | services `input_services_test.rs`: `vehicle_alerts` | With the real LED, buzzer and haptic tasks. Checks the shown colour in place of the number of LED calls |
| input.3, .4 | raise_detector: a table never flashes HBM | core `imu_test.rs`: `booting_on_a_table_never_raises` | |
| input.5 | raise_detector: raise, hold, lower | core `imu_test.rs`: `raise_hold_still_and_lower` | |
| input.6 | raise_detector: hysteresis | core `imu_test.rs`: `hysteresis_ignores_jitter_around_the_old_cutoff` | |
| input.7 | raise_detector: no dwell timer | core `imu_test.rs`: `the_pose_has_no_dwell_timer` | |
| input.8, .9 | raise_detector: same-orientation pickup, reading window | core `imu_test.rs`: `a_pickup_in_the_same_orientation_raises_for_a_limited_time` | |
| input.10 | raise_detector: invalid, NaN and shock samples | core `imu_test.rs`: `invalid_nan_and_shock_samples_cannot_raise` | |
| input.11 | raise_detector: sensor outages | core `imu_test.rs`: `only_a_long_sensor_outage_lowers` | |
| input.12 | raise_detector: a gap is no pickup | core `imu_test.rs`: `a_gap_is_not_a_pickup` | |
| input.13 to .18 | movement_detector, all scenarios | core `imu_test.rs`: `movement_detector` | Same steps in the same order |
| input.19 to .24, .25 (switch) | brightness_switch, the switch | core `imu_test.rs`: `brightness_switch_ignores_bouncing` | |
| input.25 (pose) | brightness_switch, levels, HBM and supported modes | screens `pose_brightness_test.rs`: `level_hbm_and_supported_modes` | |
| input.26 to .29 | input_router, test_input_router | control `input_router_test.rs`: `input_router` | Same steps. The Python file only built the C one |
| power.28 | test_charging_override_and_restoration | core `led_test.rs`: `charging_override_and_restoration`; services `input_services_test.rs`: `charging_led_override_and_restoration` | Logic, and the whole task with a fake strip |
| screens.9 | test_saved_mode_loading | screens `pose_brightness_test.rs`: `saved_mode_loading` | |
| screens.10 | test_stats_lifecycle_with_and_without_imu | screens `pose_brightness_test.rs`: `stats_brightness_follows_the_pose`, `a_pose_from_an_old_stats_session_is_dropped` | Real window and navigation. The boards with and without IMU and HBM are the cases. The page after Stats is the menu, not the charge page |
| (tool) | `tests/imu/raise_trace_replay.c` | `cargo run -p pm-core --example raise_trace_replay -- <log>` | Not a test. The repository has no recorded trace |

New tests, for code that had none:

| Rust test | What it compares |
| --- | --- |
| core `stick_test.rs` (5) | `convert_adc_to_axis` for every reading with many calibrations, and `powf`, bit for bit with golden `axis.txt`. A side of the stick without a range gives neutral, also for extreme and random calibrations |
| core `stick_guard_test.rs` | Ports `tests/stick_guard_test.c`: 200 ms of failed readings, a good one in between, each axis for itself |
| control `input_golden_test.rs`: `same_events_as_in_c` | Stick task, button (states, times, callbacks) and router under random input: 134,491 events of the C code with their times, golden `inputs.txt`. The file has the first lines and a hash of all |
| core `input_pins_test.rs` | Masks, error texts and warnings of the pin assignment, golden `pins_<board>.txt`, one file for each board |
| core `buzzer_test.rs` (2) | LEDC calls for all patterns and sequences, golden `buzzer_*.txt` |
| core `led_test.rs` (5) | Effects, gamma and frames under random commands, golden `led.txt` |
| core `imu_test.rs`: `detectors_match_the_c_code_bit_by_bit` | Raise and movement detector, golden `detectors.txt` |
| drivers `sensors_test.rs` (2) | Every register access and delay of SensorLib 0.5.2 for DRV2605 and QMI8658, also with an I2C error at each single access, golden `sensors.txt` |
| services `input_services_test.rs` (other 4) | Buzzer, LED and IMU tasks from init to deinit, and the order of the IMU calibration |
| services `input_pins_apply_test.rs` | New pins while the inputs run: failed write, neutral stick, released pads, watchdog, calibration of moved axes |
| screens `calibration_screens_test.rs` (2) | Both calibration pages from the first tap to the saved values |
| hal `led_strip::signal` | WS2812 pulse lengths and bit order |
