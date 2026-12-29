# Tests of the screens and games area

"screens" is `crates/screens/tests`, "lua" is `crates/lua/tests`, "core" is `crates/core/tests`.
The tests in screens `screens/` use the real window, navigation, input router, settings, power functions and game store.
Only the radio is replaced by a list of the calls. The clock is moved by the test.

| Id | Old test | Rust test | Notes |
| --- | --- | --- | --- |
| screens.8 | `tests/test_extras_screen.py`: test_confirmations_and_action_ownership | screens `screens/extras.rs`: `factory_reset_is_confirmed_once_and_restarts_only_after_success`, `shipping_mode_needs_a_charger_chip_and_no_usb`, `leaving_the_screen_drops_the_pending_action` | With the real window, dialogs and power functions. The shipping mode test runs only for boards with an SY6970 |
| screens.9 | `tests/test_stats_dimming.py`: test_saved_mode_loading | none in this area | The code is in the settings, which the store area owns. See its table |
| screens.10 | test_stats_dimming / test_stats_lifecycle_with_and_without_imu | screens `screens/stats.rs`: `dimming_follows_the_pose_and_never_outlives_the_screen`, `a_raise_keeps_the_remote_awake_only_while_dimming_is_on` | The old test does not compile today. The pose functions are tested by the input area |
| power.23 | `tests/test_charge_diagnostics.py`: test_about_rows_survive_current_visibility_changes | screens `screens/about.rs`: `charger_rows_survive_a_change_of_the_current_row` | The real SY6970 driver reads a fake chip. Boards without that chip: `rows_change_in_place_and_the_current_comes_and_goes` checks that there are 9 rows |
| net.3 | `tests/test_games.py`: test_shipping_packages_have_valid_metadata_and_size | screens `screens/games.rs`: `shipping_packages_have_valid_metadata_and_size` | Checks with the store of the firmware, not with the install script |
| net.4 | test_games / test_packages_run_and_render_with_bounded_memory | lua `games.rs`: `packages_run_and_render_with_bounded_memory` | Also `the_shipped_games_run_on_the_real_screen` in the app |
| net.5 | test_games / test_flappy_ground_collision_saves_score_and_can_restart | lua `games.rs`, same name without `test_` | |
| net.6 | test_games / test_flappy_pass_and_difficulty | lua `games.rs`, same name without `test_` | |
| net.7 | test_games / test_tetris_clear_scoring_and_collapse | lua `games.rs`, same name without `test_` | |
| net.8 | test_games / test_tetris_hold_once_per_piece | lua `games.rs`, same name without `test_` | |
| net.9 | test_games / test_whack_golden_combo_croissant_and_wine | lua `games.rs`, same name without `test_` | |
| net.10 | test_games / test_whack_escape_game_over_guard_and_stick_target | lua `games.rs`, same name without `test_` | |
| net.11 | test_games / test_idle_and_ignored_events_do_not_request_redraw | lua `games.rs`, same name without `test_` | |
| net.12 | test_games / test_whack_supports_firmware_requiring_omitted_sprite_tint | lua `games.rs`, same name without `test_` | |
| net.13 | test_games / test_runaway_callback_is_stopped | lua `games.rs`: `runaway_callback_is_stopped` | The error text is the one of the firmware |
| net.14 | test_games / test_drawing_limit_is_enforced | screens `screens/games.rs`: `drawing_is_limited_to_the_draw_callback_and_512_commands` | The limit is in the app, so the real function is tested |

screens.1 to .4, .6 and .7 are in `display.md`. screens.5 belongs to the power area.

## New tests

| Rust test | What it checks |
| --- | --- |
| screens `screen_texts.rs`, 4 tests | Texts of the Stats, About and Menu screens and score keys equal those of the C++ code: 1600 rows of telemetry, 600 rows of charger values, 300 voltages. `tests/tools/screens` makes the golden file from the C++ sources |
| core `cformat_golden_test.rs`, 4 tests | Number formats equal the `snprintf` of picolibc |
| lua `picolibc.rs`, 2 tests | Number parsing equals picolibc, math functions are at most one unit in the last place off |
| lua `vm.rs`, 8 tests | 32-bit numbers, libraries, source text only, memory and time limits, error texts |
| screens `screens/about.rs`, 2 more tests | Rows change in place, the old list stays during the exit animation |
| screens `screens/boards.rs`, 6 tests | List, connect, delete, last board, pairing, "Delete" and "Pair" never get the answers of each other |
| screens `screens/games.rs`, 12 more tests | Catalog, timing, stick and events, unchanged frames, failures, best score, textures, argument errors, sound, styles, end of a game |
| screens `screens/menu.rs`, 6 tests | Link button, quick settings with late save, failed save, power off, all buttons |
| screens `screens/pairing.rs`, 3 tests | ESP-NOW and BLE search, exit, first pairing |
| screens `screens/settings.rs`, 4 tests | All fields, preview, save, failed save |
| screens `screens/stats.rs`, 3 more tests | Telemetry and dropped updates, taps, stick and double press |
