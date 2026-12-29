# Tests of the build, the simulator and the module boundaries

IDs are those of [TESTS.md](../TESTS.md). Paths are relative to `firmware/`. Run the Python tests from `firmware/`:
`PYTHONPATH=tests/tools python tests/tools/test_boundaries.py`, and the simulator's with `cargo test` in `firmware/simulator`. All tests of the workspace pass for each of the
five boards (`PUBMOTE_BOARD`). CI runs them for Pingumote.

"Shared" means: the tested script stays, serves both firmwares and was not changed. The old test stays valid and must stay in CI.

| Old test | New test, or why there is none |
| --- | --- |
| tools.1 to tools.8, `test_cmake_inputs` | None. The script works out which files force CMake to configure again. Cargo does this itself. The only input that Cargo cannot see is `platformio.ini`, and `test_boards.py: test_cargo_rebuilds_when_platformio_ini_changes` checks that. |
| tools.9 to tools.11, `test_cmake_inputs` | None. They rebuild the ESP-IDF bootloader after a change of `sdkconfig`. The Rust build does not build a bootloader. |
| tools.12 `test_current_architecture_passes` | `test_boundaries.py`, same name |
| tools.13 `test_driver_cannot_reach_application_settings` | `test_boundaries.py`, same name |
| tools.14 `test_public_header_cannot_leak_private_dependency` | `test_boundaries.py: test_crate_cannot_use_undeclared_crate`. Rust has no headers. The components of the C++ project are crates now, so Cargo itself refuses a use without a dependency, and the test guards the list of allowed dependencies. |
| tools.15 `test_component_cannot_include_another_implementation` | Same test. The compiler itself refuses private items. |
| tools.16 `test_unregistered_source_is_rejected` | `test_boundaries.py: test_file_without_mod_line_is_rejected_in_a_module` |
| tools.17 `test_unregistered_application_source_is_rejected` | `test_boundaries.py: test_file_without_mod_line_is_rejected_in_the_application` |
| tools.18 `test_dependency_cycle_is_rejected` | Cargo refuses cycles between crates. `test_layers_do_not_reach_upward` keeps the allowed dependencies in one direction. |
| tools.19 `test_connection_globals_cannot_return` | `test_boundaries.py: test_connection_state_cannot_become_public` |
| tools.20 `test_settings_globals_cannot_return` | `test_boundaries.py: test_settings_state_cannot_become_public` |
| tools.21 `test_telemetry_globals_cannot_return` | `test_boundaries.py: test_telemetry_state_cannot_become_public` |
| tools.22 `test_pairing_cannot_reach_slint` | `test_boundaries.py: test_workers_and_drivers_cannot_use_slint` |
| tools.23 `test_worker_cannot_include_generated_slint` | `test_boundaries.py: test_workers_and_drivers_cannot_use_slint` |
| tools.24 `test_worker_cannot_reach_screen_implementation` | `test_boundaries.py: test_crate_cannot_use_undeclared_crate` |
| tools.25 `test_panel_cannot_reach_presentation` | `test_boundaries.py: test_workers_and_drivers_cannot_use_slint` |
| tools.26 `test_renderer_cannot_own_screen_lifecycle` | `test_boundaries.py`, same name |
| tools.27 to tools.30, `test_pages_publish` | Shared |
| tools.31 and tools.32, `test_simulator_visuals` | Shared. `compare_ui.py` uses this script for its report. |
| tools.33 to tools.37, `test_slint_codegen` | None. They split the C++ header that Slint generates, to compile less after a font change. Rust has no such header. |
| tools.38 to tools.41 and tools.63 to tools.65, `test_slint_codegen` | None. They move the generated font tables of the C++ code from RAM to flash. In Rust they are constants and always in flash. `size_report.py` shows `.data`, so a mistake would be seen. |
| tools.42 `test_wordmark_has_its_exact_size_and_letters_on_every_panel` | `test_fonts.py`, same name. `test_plan_equals_the_cpp_build_on_every_panel` compares the whole plan with `scripts/slint_fonts.py`. |
| tools.43 `test_compiler_embeds_pixels_for_each_wordmark_letter` | `crates/ui/tests/fonts.rs` |
| tools.44 to tools.47, `test_slint_headers` | None. They patch a C++ header of Slint. The Rust interface does not use it. |
| tools.48 every `UiState` callback is handled | `test_ui_callbacks.py` checks that each callback has a handler in `pm-screens`. The compiler checks names and types. The tests of the screens call most of them. |
| tools.49 back from Games and Extras | `crates/screens/tests/screens/extras.rs: extras_and_games_lead_back_the_way_they_came` |
| tools.50 charge texts | `crates/screens/tests/screens/charge.rs: battery_label_and_current_follow_the_charger` |
| tools.51 dimming label | `crates/screens/tests/screens/menu.rs: quick_settings_change_at_once_and_are_saved_later` |
| tools.52 connect and disconnect | `crates/screens/tests/screens/menu.rs: the_link_button_follows_the_connection` |
| tools.53 speed, rounding and miles | `crates/screens/tests/screen_texts.rs: speed_is_rounded_and_shown_in_miles` |
| tools.54 keypad | `crates/core/tests/keypad.rs: multi_tap_modes_and_delete`, and for the pages with a keypad `crates/screens/tests/network_screens.rs: password_rules` |
| tools.55 Boards list by touch | `simulator/tests/ui.rs: boards_list_actions_by_touch` |
| tools.56 display test page | `simulator/tests/ui.rs: display_test_colours_rings_contrast_and_exit` |
| tools.57 every screen renders | `simulator/tests/ui.rs: every_scenario_draws_something`. The controls window is opened only by hand. |
| tools.58 `simulator_browser_test.py` | Shared: the browser version still is the UI-only simulator. |
| tools.59 to tools.62, `simulator_publish` | Shared |

## New tests

| Test | What it checks |
| --- | --- |
| `test_boundaries.py`: `test_application_cannot_touch_the_chip`, `test_layers_do_not_reach_upward`, `test_core_has_no_clock` | The crate layers |
| `test_boundaries.py`: `test_only_exec_makes_threads`, `test_only_one_file_starts_tasks`, `test_control_path_cannot_use_embassy_timers`, `test_stick_loop_cannot_use_embassy_timers` | The rules for tasks and time |
| `test_boundaries.py: test_atomics_cannot_be_on_the_heap` | Nothing with atomics is allocated, because the heap can be PSRAM |
| `test_boundaries.py: test_comments_and_strings_are_not_paths` | The checker itself |
| `test_boards.py` (6 tests) | Pins, sizes and settings of all boards equal those of the C++ headers and `platformio.ini` |
| `test_stack_check.py` (7 tests) | The stack check of the build on a small listing: deepest calls, recursion, unknown tasks |
| `test_size_report.py` (5 tests) | The memory report on small hand-made ELF files |
| `simulator/src/*` (unit tests) | The simulated chips, the simulated board (`vesc_express/pubmote.lisp`), the commands and the link to the window |
| `simulator/tests/remote.rs` (8 tests) | The whole firmware on the real clock: stick, button and lost link, pairing, a refused pairing, sleep and wake, settings over the console and a restart, a Lua game, the hand-over of the radio to Wi-Fi and back, and the connection to the window. For all three panels. |
| `compare_ui.py` (a program, not a test) | 36 pictures on three panels against the C++ project's simulator. Results: [areas/tools.md](../areas/tools.md) |
