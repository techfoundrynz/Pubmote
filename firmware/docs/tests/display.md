# Tests of the display area

"ui" is `crates/ui/tests/ui_gestures` (`main.rs`, `ui_cache.rs`), "core" is `crates/core/tests`, "screens" is `crates/screens/tests`, "drivers" is `crates/drivers/tests`.
The names of the Rust UI tests are unchanged, unless the table says otherwise.

| Id | Old test | Rust test | Notes |
| --- | --- | --- | --- |
| display.1 | `tests/page_cache_test.cpp` | screens `chunks.rs`: `page_rows_match_a_per_pixel_model` | Same model, all four rotations |
| display.2 | `tests/dma/dma_accumulator_test.cpp` | screens `chunks.rs`: `random_scenes_reach_the_panel_exactly_once`, `a_lost_completion_is_dropped_after_250_ms`, `a_failed_transfer_only_loses_its_own_lines` | 4000 scenes, each with early and late completion. The check that nobody writes to a buffer in flight is now the type system: the bus owns the buffer |
| display.3 | ui_cache / stationary_snapshots_match_translated_ui_and_keep_incoming_content_live | ui, same name | |
| display.4 | ui_cache / rotation_replaces_old_native_pixels_then_resumes_incremental_rendering | ui, same name | Also screens `ui_loop.rs`: `a_new_rotation_shows_at_once` and the tests after it |
| display.5 | ui_cache / slide_end_repaints_the_whole_panel_over_the_last_composed_frame | ui, same name | |
| display.6 | ui_gestures / navigation_focus_waits_for_first_input | ui, same name | |
| display.7 | ui_gestures / navigation_focus_resets_on_screen_changes_and_returning_to_pages | ui, same name | |
| display.8 | ui_gestures / menu_restores_selected_item_after_returning | ui, same name | |
| display.9 | ui_gestures / returning_to_stats_resets_menu_selection_and_scroll | ui, same name | |
| display.10 | ui_gestures / gameplay_input_bypasses_ui_focus_and_preserves_exit | ui, same name | |
| display.11 | ui_gestures / stats_double_press_defaults_to_menu_and_respects_none | ui, same name | |
| display.12 | ui_gestures / initial_focus_skips_disabled_controls_and_handles_empty_pages | ui, same name | |
| display.13 | ui_gestures / dual_axis_navigation_edits_values_and_changes_pages_without_wrapping | ui, same name | |
| display.14 | ui_gestures / keyboard_arrows_follow_rows_columns_and_footer_without_wrapping | ui, same name | |
| display.15 | ui_gestures / single_axis_edits_controls_then_returns_to_focus_navigation | ui, same name | |
| display.16 | ui_gestures / page_selector_reaches_every_settings_page_and_back | ui, same name | |
| display.17 | ui_gestures / modal_traps_focus_and_processing_blocks_activation | ui, same name | |
| display.18 | ui_gestures / navigation_continues_after_closing_a_dialog | ui, same name | |
| display.19 | ui_gestures / stick_opens_connects_and_deletes_boards | ui, same name | |
| display.20 | ui_gestures / single_axis_reaches_scrolled_menu_actions_and_every_keyboard_key | ui, same name | |
| display.21 | ui_gestures / reversing_swipes_cancels_page_and_menu_navigation | ui, same name | |
| display.22 | ui_gestures / dropdown_drag_does_not_select_and_next_tap_still_works | ui, same name | |
| display.23 | ui_gestures / leaving_the_menu_while_it_scrolls_resets_it | ui, same name | |
| screens.1 to .4 | `tests/splash_boot_test.cpp` | screens `splash_boot.rs`: `splash_waits_for_the_minimum_time_and_for_boot` | One test, because the charge screen keeps its state for the session |
| screens.6 | `tests/radio/keypad_test.cpp` | core `keypad.rs`, 3 tests | |
| screens.7 | `tests/radio/ui_operation_test.cpp` | screens `ui_operation.rs`, 6 tests | |
| tools.42 | test_slint_fonts / test_wordmark_has_its_exact_size_and_letters_on_every_panel | `tests/tools/test_fonts.py` | Reads the font plan of `crates/ui/build.rs` |
| tools.43 | test_slint_fonts / test_compiler_embeds_pixels_for_each_wordmark_letter | `tests/tools/test_fonts.py` | Also `crates/ui/tests/fonts.rs` for the tables that Rust compiles |

## New tests

| Rust test | What it checks |
| --- | --- |
| drivers `panel.rs`: `drivers_do_the_same_as_the_cpp_firmware_on_every_board` | Every byte on both buses, pin change, delay, PWM call and log line of panel and touch drivers, for six boards. `tests/golden/panel.txt` was recorded from the compiled C++ code with `tests/tools/display/panel_golden.py` |
| drivers `panel.rs`: `constants_of_this_build_match_its_board` | Pins, clock and gap from the build flags |
| drivers `panel.rs`: `touch_errors_are_reported` | A controller that does not answer |
| screens `ui_loop.rs` | The real loop with the real UI, the real drivers and a panel in memory: the panel always shows what a full repaint gives, also after page slides; frame pacing; an idle UI sends nothing; brightness and power-off of other tasks between frames; touches; the start with its tasks |
| screens `ui_loop.rs`: `a_new_rotation_shows_at_once` and five more | A rotation of the running UI, also in the middle of a page change and with a finger down: the same pixels as after a start with it, partial repaints, page changes, and touches that hit the same buttons |
| screens `event_loop.rs` | The event queue and the test helper |
