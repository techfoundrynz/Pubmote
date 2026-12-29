# Tests of the C++ firmware and where they are ported

Every test that exists for the C++ firmware, by the area that ports it. Made from the sources at
commit `330bb41e`, and level with master `3bb5dd87` (firmware 0.12.1). Store.5, display.23, input.30, screens.11 and
tools.63 to tools.65 came between the two. "Today" is the result of the old test before the port, run out of tree (see
[areas/baseline.md](areas/baseline.md)). The details for each area, with the exact Rust test names,
are in `docs/tests/<area>.md`. "Rust test" names the file and the test, or the reason why the test has no
counterpart. Paths there are relative to `firmware/`. "None" is only used where there is nothing left to test.

The C and C++ tests are programs with one long `main`. To make sure that no part of them gets lost,
each scenario (a comment in the test starts one) has its own row under the row of the whole target.
The number in brackets is the count of checks written in the source. A check in a loop counts
once. A program with one scenario only has just its own row. The number of a program can be higher
than the sum of its scenarios, because its fakes check things too.

## Counts

| Area | C/C++ programs | C/C++ scenarios | Python | Rust UI | Simulator | Browser | Node | Checks in C/C++ |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| base | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| store | 2 | 3 | 0 | 0 | 0 | 0 | 0 | 42 |
| radio | 7 | 4 | 1 | 0 | 0 | 0 | 0 | 195 |
| net | 2 | 0 | 12 | 0 | 0 | 0 | 0 | 32 |
| display | 2 | 0 | 0 | 21 | 0 | 0 | 0 | 18 |
| power | 8 | 12 | 9 | 0 | 0 | 0 | 0 | 151 |
| input | 7 | 22 | 1 | 0 | 0 | 0 | 0 | 108 |
| console | 3 | 11 | 0 | 0 | 0 | 0 | 0 | 144 |
| screens | 5 | 3 | 3 | 0 | 0 | 0 | 0 | 135 |
| tools | 0 | 0 | 50 | 0 | 10 | 1 | 4 | 0 |
| **all** | **36** | **55** | **76** | **21** | **10** | **1** | **4** | **825** |

CTest knows 28 targets in `tests`, 9 in `tests/radio`, 1 in `tests/dma` and 3 repeated ones in `tests/imu`.
`wake_sources_test.cpp` is built twice, `charger_init_test.cpp` three times (SY6970, AXP2101, ADC), and
`input_router_test.c` is only built by its Python test, so
there are 36 test programs in the table.

## Old tests and their Rust tests

Rows of the tables below.

| Area | Rows | Ported | Shared, unchanged | None |
| --- | --- | --- | --- | --- |
| store | 5 | 5 | 0 | 0 |
| radio | 12 | 11 | 0 | 1 |
| net | 14 | 14 | 0 | 0 |
| display | 23 | 23 | 0 | 0 |
| power | 29 | 29 | 0 | 0 |
| input | 30 | 30 | 0 | 0 |
| console | 14 | 12 | 0 | 2 |
| screens | 11 | 11 | 0 | 0 |
| tools | 65 | 27 | 11 | 27 |
| **all** | **203** | **162** | **11** | **30** |

## base

No existing test. The board values are covered by the new tests of `tools`.

## store

| Done | ID | Test | Source | Today | Rust test |
| --- | --- | --- | --- | --- | --- |
| [x] | store.1 | **state**, whole target (34 checks) | `tests/state_test.cpp` | pass | `crates/settings/tests/settings_state.rs`, 4 tests, `crates/control/tests/stats_test.rs`, 2 tests |
| [x] | store.2 | state / test_notifications_and_reset (10) | `tests/state_test.cpp:16` |  | `crates/control/tests/stats_test.rs`: `notifications_and_reset` |
| [x] | store.3 | state / test_settings_and_pairing (18) | `tests/state_test.cpp:40` |  | `crates/settings/tests/settings_state.rs`: `settings_and_pairing`, `calibration_and_imu_limits` |
| [x] | store.4 | state / test_concurrent_snapshots (6) | `tests/state_test.cpp:83` |  | `crates/settings/tests/settings_state.rs`: `concurrent_snapshots`, `crates/control/tests/stats_test.rs`: `concurrent_snapshots` |
| [x] | store.5 | **settings_store**, whole target (8 checks) | `tests/settings_store_test.c` | pass | `crates/services/tests/settings_save.rs`: `saved_text_is_never_logged` |

## radio

| Done | ID | Test | Source | Today | Rust test |
| --- | --- | --- | --- | --- | --- |
| [x] | radio.1 | **commands**, whole target (19 checks) | `tests/commands_test.c` | pass | `crates/control/tests/commands_test.rs`: `board_telemetry`, `utilization_is_the_highest_magnitude` |
| [x] | radio.2 | **protocol**, whole target (38 checks) | `tests/protocol_test.c` | pass | `crates/core/tests/protocol_test.rs`, 4 tests, `crates/core/tests/radio_codec_golden_test.rs`: `packets_match_the_c_code` |
| [x] | radio.3 | protocol / test_encoding (12) | `tests/protocol_test.c:6` |  | `crates/core/tests/protocol_test.rs`: `encoding` |
| [x] | radio.4 | protocol / test_decoding (5) | `tests/protocol_test.c:29` |  | `crates/core/tests/protocol_test.rs`: `board_data`, `receiver_version`, `pairing` |
| [x] | radio.5 | protocol / test_decoding: Exhaustive duty bytes and all signed speed values preserve legacy rounding. (2) | `tests/protocol_test.c:37` |  | `crates/core/tests/protocol_test.rs`: `board_data`, `crates/core/tests/radio_codec_golden_test.rs`: `packets_match_the_c_code` |
| [x] | radio.6 | protocol / test_decoding: Utilization bytes follow duty: signed (negative = braking/regen), clamped to +-100 (19) | `tests/protocol_test.c:44` |  | `crates/core/tests/protocol_test.rs`: `board_data`, `crates/core/tests/radio_codec_golden_test.rs`: `packets_match_the_c_code` |
| [x] | radio.7 | **pairing**, whole target (27 checks) | `tests/pairing_test.c` | pass | `crates/control/tests/pairing_test.rs`: `pairing_steps`, `crates/settings/tests/settings_state.rs`: `settings_and_pairing` |
| [x] | radio.8 | **radio/ble**, whole target (35 checks) | `tests/radio/ble_test.c` | pass | `crates/control/tests/ble_test.rs`, 24 tests |
| [x] | radio.9 | **radio/wifi**, whole target (31 checks) | `tests/radio/wifi_test.c` | pass | `crates/net/tests/wifi.rs`, 28 tests |
| [x] | radio.10 | **radio/radio_session**, whole target (30 checks) | `tests/radio/radio_session_test.c` | pass | `crates/services/tests/radio_session_test.rs`, 6 tests |
| [x] | radio.11 | **radio/espnow**, whole target (15 checks) | `tests/radio/espnow_test.c` | pass | `crates/control/tests/espnow_test.rs`, 5 tests |
| [x] | radio.12 | test_radio / test_radio_failure_paths | `tests/test_radio.py:36` | pass (runs the 9 radio targets) | None. Cargo starts the tests above, the Python file only built the C ones. |

## net

| Done | ID | Test | Source | Today | Rust test |
| --- | --- | --- | --- | --- | --- |
| [x] | net.1 | **radio/ota**, whole target (23 checks) | `tests/radio/ota_test.c` | pass | `crates/net/tests/update.rs`, 13 tests |
| [x] | net.2 | **radio/ota_gate**, whole target (9 checks) | `tests/radio/ota_gate_test.cpp` | pass | `crates/core/tests/update_test.rs`: `leaving_and_the_last_step_exclude_each_other` |
| [x] | net.3 | test_games / test_shipping_packages_have_valid_metadata_and_size | `tests/test_games.py:38` | pass | `crates/storage/tests/game_store.rs`: `shipping_packages_have_valid_metadata_and_size`, `crates/screens/tests/screens/games.rs`: `shipping_packages_have_valid_metadata_and_size` |
| [x] | net.4 | test_games / test_packages_run_and_render_with_bounded_memory | `tests/test_games.py:44` | pass | `crates/lua/tests/games.rs`: `packages_run_and_render_with_bounded_memory` |
| [x] | net.5 | test_games / test_flappy_ground_collision_saves_score_and_can_restart | `tests/test_games.py:59` | pass | `crates/lua/tests/games.rs`: `flappy_ground_collision_saves_score_and_can_restart` |
| [x] | net.6 | test_games / test_flappy_pass_and_difficulty | `tests/test_games.py:71` | pass | `crates/lua/tests/games.rs`: `flappy_pass_and_difficulty` |
| [x] | net.7 | test_games / test_tetris_clear_scoring_and_collapse | `tests/test_games.py:80` | pass | `crates/lua/tests/games.rs`: `tetris_clear_scoring_and_collapse` |
| [x] | net.8 | test_games / test_tetris_hold_once_per_piece | `tests/test_games.py:95` | pass | `crates/lua/tests/games.rs`: `tetris_hold_once_per_piece` |
| [x] | net.9 | test_games / test_whack_golden_combo_croissant_and_wine | `tests/test_games.py:105` | pass | `crates/lua/tests/games.rs`: `whack_golden_combo_croissant_and_wine` |
| [x] | net.10 | test_games / test_whack_escape_game_over_guard_and_stick_target | `tests/test_games.py:122` | pass | `crates/lua/tests/games.rs`: `whack_escape_game_over_guard_and_stick_target` |
| [x] | net.11 | test_games / test_idle_and_ignored_events_do_not_request_redraw | `tests/test_games.py:140` | pass | `crates/lua/tests/games.rs`: `idle_and_ignored_events_do_not_request_redraw` |
| [x] | net.12 | test_games / test_whack_supports_firmware_requiring_omitted_sprite_tint | `tests/test_games.py:148` | pass | `crates/lua/tests/games.rs`: `whack_supports_firmware_requiring_omitted_sprite_tint` |
| [x] | net.13 | test_games / test_runaway_callback_is_stopped | `tests/test_games.py:164` | pass | `crates/lua/tests/games.rs`: `runaway_callback_is_stopped` |
| [x] | net.14 | test_games / test_drawing_limit_is_enforced | `tests/test_games.py:171` | pass | `crates/screens/tests/screens/games.rs`: `drawing_is_limited_to_the_draw_callback_and_512_commands` |

## display

| Done | ID | Test | Source | Today | Rust test |
| --- | --- | --- | --- | --- | --- |
| [x] | display.1 | **page_cache**, whole target (3 checks) | `tests/page_cache_test.cpp` | pass | `crates/screens/tests/chunks.rs`: `page_rows_match_a_per_pixel_model` |
| [x] | display.2 | **dma_accumulator**, whole target (15 checks) | `tests/dma/dma_accumulator_test.cpp` | does not compile (old test, new cache code) | `crates/screens/tests/chunks.rs`: `random_scenes_reach_the_panel_exactly_once`, `a_lost_completion_is_dropped_after_250_ms`, `a_failed_transfer_only_loses_its_own_lines` |
| [x] | display.3 | ui_cache / stationary_snapshots_match_translated_ui_and_keep_incoming_content_live | `tests/ui_cache.rs:74` | pass | `crates/ui/tests/ui_gestures/ui_cache.rs`: `stationary_snapshots_match_translated_ui_and_keep_incoming_content_live` |
| [x] | display.4 | ui_cache / rotation_replaces_old_native_pixels_then_resumes_incremental_rendering | `tests/ui_cache.rs:265` | pass | `crates/ui/tests/ui_gestures/ui_cache.rs`: `rotation_replaces_old_native_pixels_then_resumes_incremental_rendering` |
| [x] | display.5 | ui_cache / slide_end_repaints_the_whole_panel_over_the_last_composed_frame | `tests/ui_cache.rs:307` | pass | `crates/ui/tests/ui_gestures/ui_cache.rs`: `slide_end_repaints_the_whole_panel_over_the_last_composed_frame` |
| [x] | display.6 | ui_gestures / navigation_focus_waits_for_first_input | `tests/ui_gestures.rs:179` | pass | `crates/ui/tests/ui_gestures/main.rs`: `navigation_focus_waits_for_first_input` |
| [x] | display.7 | ui_gestures / navigation_focus_resets_on_screen_changes_and_returning_to_pages | `tests/ui_gestures.rs:238` | pass | `crates/ui/tests/ui_gestures/main.rs`: `navigation_focus_resets_on_screen_changes_and_returning_to_pages` |
| [x] | display.8 | ui_gestures / menu_restores_selected_item_after_returning | `tests/ui_gestures.rs:276` | pass | `crates/ui/tests/ui_gestures/main.rs`: `menu_restores_selected_item_after_returning` |
| [x] | display.9 | ui_gestures / returning_to_stats_resets_menu_selection_and_scroll | `tests/ui_gestures.rs:321` | pass | `crates/ui/tests/ui_gestures/main.rs`: `returning_to_stats_resets_menu_selection_and_scroll` |
| [x] | display.10 | ui_gestures / gameplay_input_bypasses_ui_focus_and_preserves_exit | `tests/ui_gestures.rs:378` | pass | `crates/ui/tests/ui_gestures/main.rs`: `gameplay_input_bypasses_ui_focus_and_preserves_exit` |
| [x] | display.11 | ui_gestures / stats_double_press_defaults_to_menu_and_respects_none | `tests/ui_gestures.rs:416` | pass | `crates/ui/tests/ui_gestures/main.rs`: `stats_double_press_defaults_to_menu_and_respects_none` |
| [x] | display.12 | ui_gestures / initial_focus_skips_disabled_controls_and_handles_empty_pages | `tests/ui_gestures.rs:440` | pass | `crates/ui/tests/ui_gestures/main.rs`: `initial_focus_skips_disabled_controls_and_handles_empty_pages` |
| [x] | display.13 | ui_gestures / dual_axis_navigation_edits_values_and_changes_pages_without_wrapping | `tests/ui_gestures.rs:478` | pass | `crates/ui/tests/ui_gestures/main.rs`: `dual_axis_navigation_edits_values_and_changes_pages_without_wrapping` |
| [x] | display.14 | ui_gestures / keyboard_arrows_follow_rows_columns_and_footer_without_wrapping | `tests/ui_gestures.rs:546` | pass | `crates/ui/tests/ui_gestures/main.rs`: `keyboard_arrows_follow_rows_columns_and_footer_without_wrapping` |
| [x] | display.15 | ui_gestures / single_axis_edits_controls_then_returns_to_focus_navigation | `tests/ui_gestures.rs:607` | pass | `crates/ui/tests/ui_gestures/main.rs`: `single_axis_edits_controls_then_returns_to_focus_navigation` |
| [x] | display.16 | ui_gestures / page_selector_reaches_every_settings_page_and_back | `tests/ui_gestures.rs:652` | pass | `crates/ui/tests/ui_gestures/main.rs`: `page_selector_reaches_every_settings_page_and_back` |
| [x] | display.17 | ui_gestures / modal_traps_focus_and_processing_blocks_activation | `tests/ui_gestures.rs:694` | pass | `crates/ui/tests/ui_gestures/main.rs`: `modal_traps_focus_and_processing_blocks_activation` |
| [x] | display.18 | ui_gestures / navigation_continues_after_closing_a_dialog | `tests/ui_gestures.rs:772` | pass | `crates/ui/tests/ui_gestures/main.rs`: `navigation_continues_after_closing_a_dialog` |
| [x] | display.19 | ui_gestures / stick_opens_connects_and_deletes_boards | `tests/ui_gestures.rs:804` | pass | `crates/ui/tests/ui_gestures/main.rs`: `stick_opens_connects_and_deletes_boards` |
| [x] | display.20 | ui_gestures / single_axis_reaches_scrolled_menu_actions_and_every_keyboard_key | `tests/ui_gestures.rs:867` | pass | `crates/ui/tests/ui_gestures/main.rs`: `single_axis_reaches_scrolled_menu_actions_and_every_keyboard_key` |
| [x] | display.21 | ui_gestures / reversing_swipes_cancels_page_and_menu_navigation | `tests/ui_gestures.rs:988` | pass | `crates/ui/tests/ui_gestures/main.rs`: `reversing_swipes_cancels_page_and_menu_navigation` |
| [x] | display.22 | ui_gestures / dropdown_drag_does_not_select_and_next_tap_still_works | `tests/ui_gestures.rs:1064` | pass | `crates/ui/tests/ui_gestures/main.rs`: `dropdown_drag_does_not_select_and_next_tap_still_works` |
| [x] | display.23 | ui_gestures / leaving_the_menu_while_it_scrolls_resets_it | `tests/ui_gestures.rs:352` | pass | `crates/ui/tests/ui_gestures/main.rs`: `leaving_the_menu_while_it_scrolls_resets_it` |

## power

| Done | ID | Test | Source | Today | Rust test |
| --- | --- | --- | --- | --- | --- |
| [x] | power.1 | **wake_hold**, whole target (12 checks) | `tests/wake_hold_test.cpp` | pass | `crates/services/tests/wake_sampler_test.rs`, 7 tests |
| [x] | power.2 | wake_hold / main (5) | `tests/wake_hold_test.cpp:154` |  | `crates/services/tests/wake_sampler_test.rs`: `only_a_hold_of_500_ms_is_confirmed`, `prepare_arms_only_valid_buttons` |
| [x] | power.3 | wake_hold / main: Main CPU uses the recorded verdict, never the later GPIO level or boot age. (2) | `tests/wake_hold_test.cpp:169` |  | `crates/services/tests/wake_sampler_test.rs`: `result_and_finish`, `crates/services/tests/power_management_test.rs`: `button_wake_needs_a_confirmed_verdict` |
| [x] | power.4 | **wake_sources_test**, whole target (26 checks) | `tests/wake_sources_test.cpp` | pass (also built as button_wake_sources_test for a board without PMU interrupt: 2 targets) | `crates/services/tests/power_management_test.rs`: `wake_sources_with_pmu_int`, `wake_sources_without_pmu_int`, `control_pins_are_held_during_sleep_and_released_at_boot` |
| [x] | power.5 | **wake_rtc_restore**, whole target (11 checks) | `tests/wake_rtc_restore_test.cpp` | pass | `crates/services/tests/wake_sampler_test.rs`: `restore_connects_the_input_before_the_hold_ends` |
| [x] | power.6 | **charger_wake**, whole target (12 checks) | `tests/charger_wake_test.cpp` | pass | `crates/services/tests/power_management_test.rs`: `only_a_new_cable_wakes_the_remote` |
| [x] | power.7 | charger_wake / main: Status/fault/charge-completion interrupts cannot undo power-off on USB. (4) | `tests/charger_wake_test.cpp:41` |  | `crates/services/tests/power_management_test.rs`: `only_a_new_cable_wakes_the_remote` |
| [x] | power.8 | charger_wake / main: A detach records no power and sleeps; the subsequent insertion can wake. (5) | `tests/charger_wake_test.cpp:47` |  | `crates/services/tests/power_management_test.rs`: `only_a_new_cable_wakes_the_remote` |
| [x] | power.9 | charger_wake / main: Unpowered faults do not wake the remote or announce a charger connection. (2) | `tests/charger_wake_test.cpp:54` |  | `crates/services/tests/power_management_test.rs`: `only_a_new_cable_wakes_the_remote` |
| [x] | power.10 | **charger_init**, whole target (17 checks) | `tests/charger_init_test.cpp` | pass (3 targets) | `crates/services/tests/charger_init_test.rs`: `sy6970`, `axp2101` |
| [x] | power.11 | charger_init / main: A healthy charger starts at once, with no added delay. (3) | `tests/charger_init_test.cpp:154` |  | `crates/services/tests/charger_init_test.rs`: `sy6970`, `axp2101` |
| [x] | power.12 | charger_init / main: Failures followed by success configure the charger exactly once. (5) | `tests/charger_init_test.cpp:161` |  | `crates/services/tests/charger_init_test.rs`: `sy6970`, `axp2101` |
| [x] | power.13 | charger_init / main: A dead bus or a wrong chip ID gives up after three attempts, still reporting an error so that power_management_init restarts the remote. (5) | `tests/charger_init_test.cpp:170` |  | `crates/services/tests/charger_init_test.rs`: `sy6970`, `axp2101` |
| [x] | power.14 | charger_init / main: Boards that measure the battery with the ADC have no bus to retry. (2) | `tests/charger_init_test.cpp:180` |  | `crates/services/tests/charger_init_test.rs`: `adc` |
| [x] | power.15 | **early_wake**, whole target (35 checks) | `tests/early_wake_test.cpp` | pass | `crates/services/tests/power_management_test.rs`: `rejected_wakes_go_back_to_sleep_before_the_charger_starts`, `crates/drivers/tests/sy6970_test.rs`: `wake_probe_only_reads_the_status_and_fault_registers` |
| [x] | power.16 | **charge_estimator**, whole target (31 checks) | `tests/charge_estimator_test.c` | pass | `crates/core/tests/charge_estimator_test.rs`: `learning_and_adaptation` |
| [x] | power.17 | charge_estimator / main (18) | `tests/charge_estimator_test.c:31` |  | `crates/core/tests/charge_estimator_test.rs`: `learning_and_adaptation` |
| [x] | power.18 | charge_estimator / main: Seed an old range not covered by the replacement battery's charge. (2) | `tests/charge_estimator_test.c:67` |  | `crates/core/tests/charge_estimator_test.rs`: `learning_and_adaptation` |
| [x] | power.19 | charge_estimator / main: Repeated partial-to-full charges update the tail and retire untouched old ranges. (6) | `tests/charge_estimator_test.c:73` |  | `crates/core/tests/charge_estimator_test.rs`: `learning_and_adaptation` |
| [x] | power.20 | **sleep_timer**, whole target (7 checks) | `tests/sleep_timer_test.c` | pass | `crates/services/tests/sleep_timer_test.rs`: `a_cancelled_or_rearmed_timer_never_shuts_down` |
| [x] | power.21 | test_charge_diagnostics / test_driver_faults_and_nonblocking_snapshot | `tests/test_charge_diagnostics.py:134` | pass (gcc only) | `crates/drivers/tests/sy6970_test.rs`: `driver_faults_and_snapshot`, `shipping_mode_refusals_and_register`, `crates/services/tests/charger_init_test.rs`: `the_ui_gets_a_snapshot_without_waiting` |
| [x] | power.22 | test_charge_diagnostics / test_source_detection_and_ir_compensation_options | `tests/test_charge_diagnostics.py:158` | pass (gcc only) | `crates/drivers/tests/sy6970_test.rs`: `source_detection_and_ir_compensation_options` |
| [x] | power.23 | test_charge_diagnostics / test_about_rows_survive_current_visibility_changes | `tests/test_charge_diagnostics.py:167` | pass (gcc only) | `crates/screens/tests/screens/about.rs`: `charger_rows_survive_a_change_of_the_current_row` |
| [x] | power.24 | test_charge_diagnostics / test_charge_current_ignores_failed_reads | `tests/test_charge_diagnostics.py:257` | pass (gcc only) | `crates/drivers/tests/sy6970_test.rs`: `charge_current_ignores_failed_reads` |
| [x] | power.25 | test_charge_estimator / test_console_reset_uses_guarded_worker | `tests/test_charge_estimator.py:189` | pass (gcc only) | `crates/services/tests/charge_time_test.rs`: `console_reset_uses_the_guarded_worker` |
| [x] | power.26 | test_charge_estimator / test_learning_and_adaptation | `tests/test_charge_estimator.py:201` | pass (gcc only) | `crates/core/tests/charge_estimator_test.rs`: `learning_and_adaptation` |
| [x] | power.27 | test_charge_estimator / test_persistence_and_factory_reset | `tests/test_charge_estimator.py:211` | pass (gcc only) | `crates/services/tests/charge_time_test.rs`: `persistence_and_factory_reset` |
| [x] | power.28 | test_charge_led / test_charging_override_and_restoration | `tests/test_charge_led.py:104` | pass (gcc only) | `crates/core/tests/led_test.rs`: `charging_override_and_restoration`, `crates/services/tests/input_services_test.rs`: `charging_led_override_and_restoration` |
| [x] | power.29 | test_shipping_mode / test_shutdown_order_and_usb_recheck | `tests/test_shipping_mode.py:87` | pass (gcc only) | `crates/services/tests/power_management_test.rs`: `shipping_mode_shutdown_order_and_usb_recheck` |

## input

| Done | ID | Test | Source | Today | Rust test |
| --- | --- | --- | --- | --- | --- |
| [x] | input.1 | **haptic_lifecycle**, whole target (4 checks) | `tests/haptic_lifecycle_test.cpp` | pass | `crates/services/tests/input_services_test.rs`: `haptic_lifecycle` |
| [x] | input.2 | **vehicle_alert**, whole target (10 checks) | `tests/vehicle_alert_test.c` | pass | `crates/services/tests/input_services_test.rs`: `vehicle_alerts` |
| [x] | input.3 | **raise_detector**, whole target (16 checks) | `tests/raise_detector_test.c` | pass (also a target of tests/imu) | `crates/core/tests/imu_test.rs`, 12 tests |
| [x] | input.4 | raise_detector / main: Booting on a table never flashes HBM. (1) | `tests/raise_detector_test.c:41` |  | `crates/core/tests/imu_test.rs`: `booting_on_a_table_never_raises` |
| [x] | input.5 | raise_detector / main: Raise, hold still beyond the old 3-second table cutoff, then lower. (2) | `tests/raise_detector_test.c:46` |  | `crates/core/tests/imu_test.rs`: `raise_hold_still_and_lower` |
| [x] | input.6 | raise_detector / main: Hysteresis keeps the viewing state despite jitter around the old cutoff. (1) | `tests/raise_detector_test.c:54` |  | `crates/core/tests/imu_test.rs`: `hysteresis_ignores_jitter_around_the_old_cutoff` |
| [x] | input.7 | raise_detector / main: Pose detection has no dwell timer. Switch bounce is tested separately. (3) | `tests/raise_detector_test.c:61` |  | `crates/core/tests/imu_test.rs`: `the_pose_has_no_dwell_timer` |
| [x] | input.8 | raise_detector / main: A same-orientation pickup with acceleration can arm the detector. (1) | `tests/raise_detector_test.c:71` |  | `crates/core/tests/imu_test.rs`: `a_pickup_in_the_same_orientation_raises_for_a_limited_time` |
| [x] | input.9 | raise_detector / main: The bounded reading window expires and a stationary pose cannot retrigger. (2) | `tests/raise_detector_test.c:78` |  | `crates/core/tests/imu_test.rs`: `a_pickup_in_the_same_orientation_raises_for_a_limited_time` |
| [x] | input.10 | raise_detector / main: Invalid, NaN and shock samples cannot enable HBM. (1) | `tests/raise_detector_test.c:84` |  | `crates/core/tests/imu_test.rs`: `invalid_nan_and_shock_samples_cannot_raise` |
| [x] | input.11 | raise_detector / main: Short sensor outages keep HBM steady; sustained outages turn it off. (3) | `tests/raise_detector_test.c:96` |  | `crates/core/tests/imu_test.rs`: `only_a_long_sensor_outage_lowers` |
| [x] | input.12 | raise_detector / main: A gap does not fabricate pickup motion from a static face-up sample. (1) | `tests/raise_detector_test.c:108` |  | `crates/core/tests/imu_test.rs`: `a_gap_is_not_a_pickup` |
| [x] | input.13 | **movement_detector**, whole target (18 checks) | `tests/movement_detector_test.c` | pass (also a target of tests/imu) | `crates/core/tests/imu_test.rs`: `movement_detector` |
| [x] | input.14 | movement_detector / main: Face-up on a charger, including small vibration, never emits movement. (1) | `tests/movement_detector_test.c:9` |  | `crates/core/tests/imu_test.rs`: `movement_detector` |
| [x] | input.15 | movement_detector / main: A pickup with unchanged orientation triggers after two samples. (4) | `tests/movement_detector_test.c:12` |  | `crates/core/tests/imu_test.rs`: `movement_detector` |
| [x] | input.16 | movement_detector / main: Rotation is movement too; neither a particular face nor gravity magnitude is required. (2) | `tests/movement_detector_test.c:18` |  | `crates/core/tests/imu_test.rs`: `movement_detector` |
| [x] | input.17 | movement_detector / main: Fresh samples after an outage seed the baseline without waking. (2) | `tests/movement_detector_test.c:21` |  | `crates/core/tests/imu_test.rs`: `movement_detector` |
| [x] | input.18 | movement_detector / main: One isolated spike and invalid samples cannot trigger wake. (9) | `tests/movement_detector_test.c:24` |  | `crates/core/tests/imu_test.rs`: `movement_detector` |
| [x] | input.19 | **brightness_switch**, whole target (38 checks) | `tests/imu/brightness_switch_test.cpp` | pass (also a target of tests/imu) | `crates/core/tests/imu_test.rs`: `brightness_switch_ignores_bouncing` |
| [x] | input.20 | brightness_switch / main: First change is immediate, even at startup; identical requests do nothing. (2) | `tests/imu/brightness_switch_test.cpp:18` |  | `crates/core/tests/imu_test.rs`: `brightness_switch_ignores_bouncing` |
| [x] | input.21 | brightness_switch / main: Bounce both ways inside the window without changing the display. (3) | `tests/imu/brightness_switch_test.cpp:21` |  | `crates/core/tests/imu_test.rs`: `brightness_switch_ignores_bouncing` |
| [x] | input.22 | brightness_switch / main: Returning to the original state leaves no delayed opposite change queued. (1) | `tests/imu/brightness_switch_test.cpp:25` |  | `crates/core/tests/imu_test.rs`: `brightness_switch_ignores_bouncing` |
| [x] | input.23 | brightness_switch / main: A fresh request after the window applies immediately, with no pose dwell. (6) | `tests/imu/brightness_switch_test.cpp:27` |  | `crates/core/tests/imu_test.rs`: `brightness_switch_ignores_bouncing` |
| [x] | input.24 | brightness_switch / main: A persistent opposite request is retried from the latest state at 500 ms; suppressed samples do not restart the bounce window. (2) | `tests/imu/brightness_switch_test.cpp:34` |  | `crates/core/tests/imu_test.rs`: `brightness_switch_ignores_bouncing` |
| [x] | input.25 | brightness_switch / main: Entering a new Stats session resets the switch guard. (24) | `tests/imu/brightness_switch_test.cpp:39` |  | `crates/core/tests/imu_test.rs`: `brightness_switch_ignores_bouncing`, `crates/screens/tests/pose_brightness_test.rs`: `level_hbm_and_supported_modes` |
| [x] | input.26 | **input_router**, whole target (14 checks) | `tests/input_router_test.c` | pass (run by test_input_router.py) | `crates/control/tests/input_router_test.rs`: `input_router` |
| [x] | input.27 | input_router / main (2) | `tests/input_router_test.c:11` |  | `crates/control/tests/input_router_test.rs`: `input_router` |
| [x] | input.28 | input_router / main: Returning to Stats while holding Up cannot forward the navigation input. (12) | `tests/input_router_test.c:20` |  | `crates/control/tests/input_router_test.rs`: `input_router` |
| [x] | input.29 | test_input_router / test_neutral_handoff_and_navigation_repeat | `tests/test_input_router.py:12` | pass | `crates/control/tests/input_router_test.rs`: `input_router` |
| [x] | input.30 | **stick_guard**, whole target (8 checks) | `tests/stick_guard_test.c` | pass | `crates/core/tests/stick_guard_test.rs`: `a_short_failure_holds_the_value_and_a_longer_one_goes_neutral`; with the real task `crates/control/tests/stick_to_board_test.rs`: `an_adc_that_fails_goes_neutral_after_200_ms`, `each_axis_has_its_own_time` |

## console

| Done | ID | Test | Source | Today | Rust test |
| --- | --- | --- | --- | --- | --- |
| [x] | console.1 | **console_boot**, whole target (5 checks) | `tests/console_boot_test.cpp` | pass | `crates/services/tests/console.rs`: `starts_once_and_only_after_the_splash_screen` |
| [x] | console.2 | **settings_console**, whole target (117 checks) | `tests/settings_console_test.c` | pass | `crates/services/tests/settings_console.rs`, 7 tests |
| [x] | console.3 | settings_console / test_allocation_failures (2) | `tests/settings_console_test.c:327` |  | None. The reply is written into one `String`, so it cannot be partial. Without memory the remote restarts. |
| [x] | console.4 | settings_console / test_allocation_failures: Never return a partial schema that could silently hide settings. (6) | `tests/settings_console_test.c:340` |  | None. The reply is written into one `String`, so it cannot be partial. Without memory the remote restarts. |
| [x] | console.5 | settings_console / test_input_record (4) | `tests/settings_console_test.c:365` |  | `crates/services/tests/settings_console.rs`: `pins_and_calibration_are_one_record` |
| [x] | console.6 | settings_console / test_input_record: A commit error can leave the new blob durable. It must still be a complete pair. (5) | `tests/settings_console_test.c:378` |  | `crates/services/tests/settings_console.rs`: `pins_and_calibration_are_one_record` |
| [x] | console.7 | settings_console / test_input_record: Truncated or future records must not overwrite the caller's defaults. (3) | `tests/settings_console_test.c:386` |  | `crates/services/tests/settings_save.rs`: `truncated_and_future_input_records_are_not_used` |
| [x] | console.8 | settings_console / test_calibration_needed (4) | `tests/settings_console_test.c:395` |  | `crates/services/tests/settings_console.rs`: `calibration_needed`, `crates/services/tests/settings_save.rs`: `calibration_needed` |
| [x] | console.9 | settings_console / test_records_and_pairing (19) | `tests/settings_console_test.c:418` |  | `crates/services/tests/settings_console.rs`: `records_and_pairing` |
| [x] | console.10 | settings_console / test_records_and_pairing: A remap resets the moved axis, then the patch's own calibration wins. (13) | `tests/settings_console_test.c:448` |  | `crates/services/tests/settings_console.rs`: `records_and_pairing` |
| [x] | console.11 | settings_console / test_records_and_pairing: A shorter list without a default keeps the index valid. (3) | `tests/settings_console_test.c:490` |  | `crates/services/tests/settings_console.rs`: `records_and_pairing` |
| [x] | console.12 | settings_console / test_device_preferences (28) | `tests/settings_console_test.c:497` |  | `crates/services/tests/settings_console.rs`: `device_preferences`, `two_changes_before_the_ui_looks_count_as_one` |
| [x] | console.13 | settings_console / main: Optional mode permits the JS suite to consume actual firmware metadata. (26) | `tests/settings_console_test.c:565` |  | `crates/services/tests/settings_console.rs`: `accepts_and_rejects` |
| [x] | console.14 | **radio/diagnostic**, whole target (22 checks) | `tests/radio/diagnostic_test.c` | pass | `crates/services/tests/diagnostic_log.rs`: `capture_and_failure_paths` |

## screens

| Done | ID | Test | Source | Today | Rust test |
| --- | --- | --- | --- | --- | --- |
| [x] | screens.1 | **splash_boot**, whole target (8 checks) | `tests/splash_boot_test.cpp` | pass | `crates/screens/tests/splash_boot.rs`: `splash_waits_for_the_minimum_time_and_for_boot` |
| [x] | screens.2 | splash_boot / main: A slow radio keeps the splash up after its minimum timer has fired. (3) | `tests/splash_boot_test.cpp:74` |  | `crates/screens/tests/splash_boot.rs`: `splash_waits_for_the_minimum_time_and_for_boot` |
| [x] | screens.3 | splash_boot / main: A fast radio and early taps still cannot bypass the visible minimum. (2) | `tests/splash_boot_test.cpp:85` |  | `crates/screens/tests/splash_boot.rs`: `splash_waits_for_the_minimum_time_and_for_boot` |
| [x] | screens.4 | splash_boot / main: Finishing boot preserves the charger routing and ignores later exit requests. (3) | `tests/splash_boot_test.cpp:97` |  | `crates/screens/tests/splash_boot.rs`: `splash_waits_for_the_minimum_time_and_for_boot` |
| [x] | screens.5 | **charge_screen_state**, whole target (47 checks) | `tests/charge_screen_state_test.cpp` | pass | `crates/core/tests/charge_screen_state_test.rs`: `charge_screen_state` |
| [x] | screens.6 | **radio/keypad**, whole target (26 checks) | `tests/radio/keypad_test.cpp` | pass | `crates/core/tests/keypad.rs`, 3 tests |
| [x] | screens.7 | **radio/ui_operation**, whole target (44 checks) | `tests/radio/ui_operation_test.cpp` | pass | `crates/screens/tests/ui_operation.rs`, 6 tests |
| [x] | screens.8 | test_extras_screen / test_confirmations_and_action_ownership | `tests/test_extras_screen.py:89` | pass (gcc only) | `crates/screens/tests/screens/extras.rs`: `factory_reset_is_confirmed_once_and_restarts_only_after_success`, `shipping_mode_needs_a_charger_chip_and_no_usb`, `leaving_the_screen_drops_the_pending_action` |
| [x] | screens.9 | test_stats_dimming / test_saved_mode_loading | `tests/test_stats_dimming.py:177` | fails to compile (old stub lacks INPUT_ACTION_STICK_LEFT/RIGHT) | `crates/screens/tests/pose_brightness_test.rs`: `saved_mode_loading` |
| [x] | screens.10 | test_stats_dimming / test_stats_lifecycle_with_and_without_imu | `tests/test_stats_dimming.py:222` | fails to compile (old stub lacks INPUT_ACTION_STICK_LEFT/RIGHT) | `crates/screens/tests/pose_brightness_test.rs`: `stats_brightness_follows_the_pose`, `a_pose_from_an_old_stats_session_is_dropped`, `crates/screens/tests/screens/stats.rs`: `dimming_follows_the_pose_and_never_outlives_the_screen` |
| [x] | screens.11 | **boards_screen**, whole target (10 checks) | `tests/boards_screen_test.cpp` | pass | `crates/screens/tests/screens/boards.rs`: `delete_and_pair_never_get_the_answers_of_each_other` |

## tools

| Done | ID | Test | Source | Today | Rust test |
| --- | --- | --- | --- | --- | --- |
| [x] | tools.1 | test_cmake_inputs / test_legacy_cache_is_invalidated | `tests/test_cmake_inputs.py:31` | pass | None. Cargo does this itself. For `platformio.ini`: `tests/tools/test_boards.py`: `test_cargo_rebuilds_when_platformio_ini_changes`. |
| [x] | tools.2 | test_cmake_inputs / test_unchanged_definitions_keep_cache | `tests/test_cmake_inputs.py:36` | pass | None. Cargo does this itself. For `platformio.ini`: `tests/tools/test_boards.py`: `test_cargo_rebuilds_when_platformio_ini_changes`. |
| [x] | tools.3 | test_cmake_inputs / test_removed_source_entry_invalidates_even_with_preserved_timestamp | `tests/test_cmake_inputs.py:41` | pass | None. Cargo does this itself. For `platformio.ini`: `tests/tools/test_boards.py`: `test_cargo_rebuilds_when_platformio_ini_changes`. |
| [x] | tools.4 | test_cmake_inputs / test_added_and_deleted_manifests_change_fingerprint | `tests/test_cmake_inputs.py:48` | pass | None. Cargo does this itself. For `platformio.ini`: `tests/tools/test_boards.py`: `test_cargo_rebuilds_when_platformio_ini_changes`. |
| [x] | tools.5 | test_cmake_inputs / test_arguments_change_fingerprint | `tests/test_cmake_inputs.py:57` | pass | None. Cargo does this itself. For `platformio.ini`: `tests/tools/test_boards.py`: `test_cargo_rebuilds_when_platformio_ini_changes`. |
| [x] | tools.6 | test_cmake_inputs / test_header_preparer_changes_invalidate_staged_headers | `tests/test_cmake_inputs.py:61` | pass | None. Cargo does this itself. For `platformio.ini`: `tests/tools/test_boards.py`: `test_cargo_rebuilds_when_platformio_ini_changes`. |
| [x] | tools.7 | test_cmake_inputs / test_non_build_files_do_not_invalidate | `tests/test_cmake_inputs.py:71` | pass | None. Cargo does this itself. For `platformio.ini`: `tests/tools/test_boards.py`: `test_cargo_rebuilds_when_platformio_ini_changes`. |
| [x] | tools.8 | test_cmake_inputs / test_fresh_build_needs_no_invalidation | `tests/test_cmake_inputs.py:77` | pass | None. Cargo does this itself. For `platformio.ini`: `tests/tools/test_boards.py`: `test_cargo_rebuilds_when_platformio_ini_changes`. |
| [x] | tools.9 | test_cmake_inputs / test_sdk_change_refreshes_bootloader_even_after_app_reconfigured | `tests/test_cmake_inputs.py:80` | pass | None. The Rust build has no ESP-IDF project to configure again. `tools/build_bootloader.py` makes the bootloader. |
| [x] | tools.10 | test_cmake_inputs / test_missing_bootloader_cache_also_invalidates_its_api_reply | `tests/test_cmake_inputs.py:105` | pass | None. The Rust build has no ESP-IDF project to configure again. `tools/build_bootloader.py` makes the bootloader. |
| [x] | tools.11 | test_cmake_inputs / test_missing_sdkconfig_does_not_touch_build_artifacts | `tests/test_cmake_inputs.py:116` | pass | None. The Rust build has no ESP-IDF project to configure again. `tools/build_bootloader.py` makes the bootloader. |
| [x] | tools.12 | test_firmware_boundaries / test_current_architecture_passes | `tests/test_firmware_boundaries.py:29` | pass | `tests/tools/test_boundaries.py`: `test_current_architecture_passes` |
| [x] | tools.13 | test_firmware_boundaries / test_driver_cannot_reach_application_settings | `tests/test_firmware_boundaries.py:32` | pass | `tests/tools/test_boundaries.py`: `test_driver_cannot_reach_application_settings` |
| [x] | tools.14 | test_firmware_boundaries / test_public_header_cannot_leak_private_dependency | `tests/test_firmware_boundaries.py:36` | pass | `tests/tools/test_boundaries.py`: `test_crate_cannot_use_undeclared_crate` |
| [x] | tools.15 | test_firmware_boundaries / test_component_cannot_include_another_implementation | `tests/test_firmware_boundaries.py:40` | pass | `tests/tools/test_boundaries.py`: `test_crate_cannot_use_undeclared_crate` |
| [x] | tools.16 | test_firmware_boundaries / test_unregistered_source_is_rejected | `tests/test_firmware_boundaries.py:44` | pass | `tests/tools/test_boundaries.py`: `test_file_without_mod_line_is_rejected_in_a_module` |
| [x] | tools.17 | test_firmware_boundaries / test_unregistered_application_source_is_rejected | `tests/test_firmware_boundaries.py:48` | pass | `tests/tools/test_boundaries.py`: `test_file_without_mod_line_is_rejected_in_the_application` |
| [x] | tools.18 | test_firmware_boundaries / test_dependency_cycle_is_rejected | `tests/test_firmware_boundaries.py:52` | pass | `tests/tools/test_boundaries.py`: `test_layers_do_not_reach_upward` |
| [x] | tools.19 | test_firmware_boundaries / test_connection_globals_cannot_return | `tests/test_firmware_boundaries.py:58` | pass | `tests/tools/test_boundaries.py`: `test_connection_state_cannot_become_public` |
| [x] | tools.20 | test_firmware_boundaries / test_settings_globals_cannot_return | `tests/test_firmware_boundaries.py:62` | pass | `tests/tools/test_boundaries.py`: `test_settings_state_cannot_become_public` |
| [x] | tools.21 | test_firmware_boundaries / test_telemetry_globals_cannot_return | `tests/test_firmware_boundaries.py:66` | pass | `tests/tools/test_boundaries.py`: `test_telemetry_state_cannot_become_public` |
| [x] | tools.22 | test_firmware_boundaries / test_pairing_cannot_reach_slint | `tests/test_firmware_boundaries.py:70` | pass | `tests/tools/test_boundaries.py`: `test_workers_and_drivers_cannot_use_slint` |
| [x] | tools.23 | test_firmware_boundaries / test_worker_cannot_include_generated_slint | `tests/test_firmware_boundaries.py:74` | pass | `tests/tools/test_boundaries.py`: `test_workers_and_drivers_cannot_use_slint` |
| [x] | tools.24 | test_firmware_boundaries / test_worker_cannot_reach_screen_implementation | `tests/test_firmware_boundaries.py:78` | pass | `tests/tools/test_boundaries.py`: `test_crate_cannot_use_undeclared_crate` |
| [x] | tools.25 | test_firmware_boundaries / test_panel_cannot_reach_presentation | `tests/test_firmware_boundaries.py:82` | pass | `tests/tools/test_boundaries.py`: `test_workers_and_drivers_cannot_use_slint` |
| [x] | tools.26 | test_firmware_boundaries / test_renderer_cannot_own_screen_lifecycle | `tests/test_firmware_boundaries.py:86` | pass | `tests/tools/test_boundaries.py`: `test_renderer_cannot_own_screen_lifecycle` |
| [x] | tools.27 | test_pages_publish / test_root_deploy_preserves_previews_and_domain | `tests/test_pages_publish.py:12` | pass | Shared, the script did not change. |
| [x] | tools.28 | test_pages_publish / test_preview_replacement_cleanup_and_immutable_release | `tests/test_pages_publish.py:25` | pass | Shared, the script did not change. |
| [x] | tools.29 | test_pages_publish / test_rejects_path_escape_and_nonstatic_artifacts | `tests/test_pages_publish.py:41` | pass | Shared, the script did not change. |
| [x] | tools.30 | test_pages_publish / test_pr_revision_paths_replace_old_builds_and_keep_a_landing_page | `tests/test_pages_publish.py:52` | pass | Shared, the script did not change. |
| [x] | tools.31 | test_simulator_visuals / test_reports_identical_changed_resized_added_and_removed | `tests/test_simulator_visuals.py:14` | pass | Shared, `tests/tools/compare_ui.py` uses the script. |
| [x] | tools.32 | test_simulator_visuals / test_tolerance_and_alpha_changes | `tests/test_simulator_visuals.py:34` | pass | Shared, `tests/tools/compare_ui.py` uses the script. |
| [x] | tools.33 | test_slint_codegen / test_private_font_changes_do_not_change_public_api | `tests/test_slint_codegen.py:11` | pass | None. They split a header that Slint generates for C++. |
| [x] | tools.34 | test_slint_codegen / test_preserves_all_declaration_types_and_bounds | `tests/test_slint_codegen.py:21` | pass | None. They split a header that Slint generates for C++. |
| [x] | tools.35 | test_slint_codegen / test_rejects_public_inline_resource_references | `tests/test_slint_codegen.py:30` | pass | None. They split a header that Slint generates for C++. |
| [x] | tools.36 | test_slint_codegen / test_preserves_unicode_in_public_api | `tests/test_slint_codegen.py:37` | pass | None. They split a header that Slint generates for C++. |
| [x] | tools.37 | test_slint_codegen / test_rejects_unrecognized_generator_output | `tests/test_slint_codegen.py:44` | pass | None. They split a header that Slint generates for C++. |
| [x] | tools.38 | test_slint_codegen / test_flash_requires_constant_initialization_and_preserves_runtime_code | `tests/test_slint_codegen.py:59` | pass | None. The font tables are constants in Rust, always in flash. |
| [x] | tools.39 | test_slint_codegen / test_unknown_font_definition_fails_instead_of_silently_using_ram | `tests/test_slint_codegen.py:67` | pass | None. The font tables are constants in Rust, always in flash. |
| [x] | tools.40 | test_slint_codegen / test_unknown_generator_slice_fails_instead_of_silently_using_ram | `tests/test_slint_codegen.py:71` | pass | None. The font tables are constants in Rust, always in flash. |
| [x] | tools.41 | test_slint_codegen / test_no_font_definitions_is_unchanged | `tests/test_slint_codegen.py:75` | pass | None. The font tables are constants in Rust, always in flash. |
| [x] | tools.42 | test_slint_fonts / test_wordmark_has_its_exact_size_and_letters_on_every_panel | `tests/test_slint_fonts.py:24` | pass | `tests/tools/test_fonts.py`: `test_wordmark_has_its_exact_size_and_letters_on_every_panel` |
| [x] | tools.43 | test_slint_fonts / test_compiler_embeds_pixels_for_each_wordmark_letter | `tests/test_slint_fonts.py:33` | pass | `crates/ui/tests/fonts.rs`, 1 tests |
| [x] | tools.44 | test_slint_headers / test_bounds_peers_in_staged_headers_without_editing_download | `tests/test_slint_headers.py:12` | pass (gcc only) | None. They patch a C++ header of Slint. |
| [x] | tools.45 | test_slint_headers / test_firmware_searches_the_staged_headers | `tests/test_slint_headers.py:35` | pass (gcc only) | None. They patch a C++ header of Slint. |
| [x] | tools.46 | test_slint_headers / test_expired_control_blocks_are_bounded_without_model_notifications | `tests/test_slint_headers.py:42` | pass (gcc only) | None. They patch a C++ header of Slint. |
| [x] | tools.47 | test_slint_headers / test_rejects_changed_pinned_model_header | `tests/test_slint_headers.py:89` | pass (gcc only) | None. They patch a C++ header of Slint. |
| [x] | tools.48 | simulator.py test / every UiState callback is handled without a panic | `simulator/main.rs:1066` | pass | `tests/tools/test_ui_callbacks.py`: `test_every_callback_has_one_handler` |
| [x] | tools.49 | simulator.py test / extras, games and about navigation | `simulator/main.rs:1087` | pass | `crates/screens/tests/screens/extras.rs`: `extras_and_games_lead_back_the_way_they_came` |
| [x] | tools.50 | simulator.py test / charge telemetry, label and current | `simulator/main.rs:1097` | pass | `crates/screens/tests/screens/charge.rs`: `battery_label_and_current_follow_the_charger` |
| [x] | tools.51 | simulator.py test / dimming label cycle | `simulator/main.rs:1114` | pass | `crates/screens/tests/screens/menu.rs`: `quick_settings_change_at_once_and_are_saved_later` |
| [x] | tools.52 | simulator.py test / connect and disconnect | `simulator/main.rs:1120` | pass | `crates/screens/tests/screens/menu.rs`: `the_link_button_follows_the_connection` |
| [x] | tools.53 | simulator.py test / speed text rounding and MPH | `simulator/main.rs:1130` | pass | `crates/screens/tests/screen_texts.rs`: `speed_is_rounded_and_shown_in_miles` |
| [x] | tools.54 | simulator.py test / Wi-Fi keypad cycling, delete, name then password | `simulator/main.rs:1141` | pass | `crates/core/tests/keypad.rs`: `multi_tap_modes_and_delete` |
| [x] | tools.55 | simulator.py test / Boards list actions by touch (verify_boards_actions) | `simulator/main.rs:917` | pass | `simulator/tests/ui.rs`: `boards_list_actions_by_touch` |
| [x] | tools.56 | simulator.py test / display test page colours, rings, contrast, exit (verify_display_test) | `simulator/main.rs:719` | pass | `simulator/tests/ui.rs`: `display_test_colours_rings_contrast_and_exit` |
| [x] | tools.57 | simulator.py test / 14 screens and the controls window render | `simulator/main.rs:1182` | pass | `simulator/tests/ui.rs`: `every_scenario_draws_something` |
| [x] | tools.58 | simulator_browser_test.py (whole script) | `tests/simulator_browser_test.py` | not run: needs Playwright and a browser | Shared, the browser version and its publishing did not change. |
| [x] | tools.59 | simulator_publish / publishes the current PR and skips a superseded revision | `tests/simulator_publish_test.cjs:28` | pass | Shared, the browser version and its publishing did not change. |
| [x] | tools.60 | simulator_publish / rejects forged release payloads and tag SHA mismatches | `tests/simulator_publish_test.cjs:42` | pass | Shared, the browser version and its publishing did not change. |
| [x] | tools.61 | simulator_publish / closed PR cleanup uses the trusted event number | `tests/simulator_publish_test.cjs:55` | pass | Shared, the browser version and its publishing did not change. |
| [x] | tools.62 | simulator_publish / release reporting preserves existing notes and replaces its own footer | `tests/simulator_publish_test.cjs:62` | pass | Shared, the browser version and its publishing did not change. |
| [x] | tools.63 | test_slint_codegen / test_slint_1_20_tables_are_recognized | `tests/test_slint_codegen.py:78` | pass | None. The font tables are constants in Rust, always in flash. |
| [x] | tools.64 | test_slint_codegen / test_changed_type_names_fail_instead_of_silently_using_ram | `tests/test_slint_codegen.py:91` | pass | None. The font tables are constants in Rust, always in flash. |
| [x] | tools.65 | test_slint_codegen / test_a_ui_without_font_tables_fails | `tests/test_slint_codegen.py:97` | pass | None. The font tables are constants in Rust, always in flash. |

## Unchanged, not firmware

These test the web flasher and the API worker. The port does not touch that code, so they stay as they are.

| Test file | Cases |
| --- | --- |
| `api/tests/ota-web.test.ts` | 9 |
| `api/tests/ota.test.ts` | 4 |
| `firmware_tool/tests/diagnosticsProtocol.test.ts` | 4 |
| `firmware_tool/tests/espService.test.ts` | 14 |
| `firmware_tool/tests/flashing.test.ts` | 8 |
| `firmware_tool/tests/settingsBackup.test.ts` | 10 |
| `firmware_tool/tests/settingsProtocol.test.ts` | 16 |
| `firmware_tool/tsconfig.test.json` | 0 |
| **all** | **65** |
