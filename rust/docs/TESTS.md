# Tests of the C++ firmware and where they are ported

Every test that exists for the C++ firmware, by the area that ports it. Made from the sources at
commit `330bb41e`. "Today" is the result of the old test before the port, run out of tree (see
[areas/baseline.md](areas/baseline.md)). The details for each area, with the exact Rust test names,
are in `docs/tests/<area>.md`. Fill in "Rust test" with the file and test name, or the reason why
the test has no counterpart.

The C and C++ tests are programs with one long `main`. To make sure that no part of them gets lost,
each scenario (a comment in the test starts one) has its own row under the row of the whole target.
The number in brackets is the count of checks written in the source. A check in a loop counts
once. A program with one scenario only has just its own row. The number of a program can be higher
than the sum of its scenarios, because its fakes check things too.

## Counts

| Area | C/C++ programs | C/C++ scenarios | Python | Rust UI | Simulator | Browser | Node | Checks in C/C++ |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| base | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| store | 1 | 3 | 0 | 0 | 0 | 0 | 0 | 34 |
| radio | 7 | 4 | 1 | 0 | 0 | 0 | 0 | 195 |
| net | 2 | 0 | 12 | 0 | 0 | 0 | 0 | 32 |
| display | 2 | 0 | 0 | 20 | 0 | 0 | 0 | 18 |
| power | 8 | 12 | 9 | 0 | 0 | 0 | 0 | 151 |
| input | 6 | 22 | 1 | 0 | 0 | 0 | 0 | 100 |
| console | 3 | 11 | 0 | 0 | 0 | 0 | 0 | 144 |
| screens | 4 | 3 | 3 | 0 | 0 | 0 | 0 | 125 |
| tools | 0 | 0 | 47 | 0 | 10 | 1 | 4 | 0 |
| **all** | **33** | **55** | **73** | **20** | **10** | **1** | **4** | **799** |

CTest knows 25 targets in `tests`, 9 in `tests/radio`, 1 in `tests/dma` and 3 repeated ones in `tests/imu`.
`wake_sources_test.cpp` is built twice, `charger_init_test.cpp` three times (SY6970, AXP2101, ADC), and
`input_router_test.c` is only built by its Python test, so
there are 33 test programs in the table.

## base

No existing test. The board values are covered by the new tests of `tools`.

## store

| Done | ID | Test | Source | Today | Rust test |
| --- | --- | --- | --- | --- | --- |
| [ ] | store.1 | **state**, whole target (34 checks) | `tests/state_test.cpp` | pass |  |
| [ ] | store.2 | state / test_notifications_and_reset (10) | `tests/state_test.cpp:16` |  |  |
| [ ] | store.3 | state / test_settings_and_pairing (18) | `tests/state_test.cpp:40` |  |  |
| [ ] | store.4 | state / test_concurrent_snapshots (6) | `tests/state_test.cpp:83` |  |  |

## radio

| Done | ID | Test | Source | Today | Rust test |
| --- | --- | --- | --- | --- | --- |
| [ ] | radio.1 | **commands**, whole target (19 checks) | `tests/commands_test.c` | pass |  |
| [ ] | radio.2 | **protocol**, whole target (38 checks) | `tests/protocol_test.c` | pass |  |
| [ ] | radio.3 | protocol / test_encoding (12) | `tests/protocol_test.c:6` |  |  |
| [ ] | radio.4 | protocol / test_decoding (5) | `tests/protocol_test.c:29` |  |  |
| [ ] | radio.5 | protocol / test_decoding: Exhaustive duty bytes and all signed speed values preserve legacy rounding. (2) | `tests/protocol_test.c:37` |  |  |
| [ ] | radio.6 | protocol / test_decoding: Utilization bytes follow duty: signed (negative = braking/regen), clamped to +-100 (19) | `tests/protocol_test.c:44` |  |  |
| [ ] | radio.7 | **pairing**, whole target (27 checks) | `tests/pairing_test.c` | pass |  |
| [ ] | radio.8 | **radio/ble**, whole target (35 checks) | `tests/radio/ble_test.c` | pass |  |
| [ ] | radio.9 | **radio/wifi**, whole target (31 checks) | `tests/radio/wifi_test.c` | pass |  |
| [ ] | radio.10 | **radio/radio_session**, whole target (30 checks) | `tests/radio/radio_session_test.c` | pass |  |
| [ ] | radio.11 | **radio/espnow**, whole target (15 checks) | `tests/radio/espnow_test.c` | pass |  |
| [ ] | radio.12 | test_radio / test_radio_failure_paths | `tests/test_radio.py:36` | pass (runs the 9 radio targets) |  |

## net

| Done | ID | Test | Source | Today | Rust test |
| --- | --- | --- | --- | --- | --- |
| [ ] | net.1 | **radio/ota**, whole target (23 checks) | `tests/radio/ota_test.c` | pass |  |
| [ ] | net.2 | **radio/ota_gate**, whole target (9 checks) | `tests/radio/ota_gate_test.cpp` | pass |  |
| [ ] | net.3 | test_games / test_shipping_packages_have_valid_metadata_and_size | `tests/test_games.py:38` | pass |  |
| [ ] | net.4 | test_games / test_packages_run_and_render_with_bounded_memory | `tests/test_games.py:44` | pass |  |
| [ ] | net.5 | test_games / test_flappy_ground_collision_saves_score_and_can_restart | `tests/test_games.py:59` | pass |  |
| [ ] | net.6 | test_games / test_flappy_pass_and_difficulty | `tests/test_games.py:71` | pass |  |
| [ ] | net.7 | test_games / test_tetris_clear_scoring_and_collapse | `tests/test_games.py:80` | pass |  |
| [ ] | net.8 | test_games / test_tetris_hold_once_per_piece | `tests/test_games.py:95` | pass |  |
| [ ] | net.9 | test_games / test_whack_golden_combo_croissant_and_wine | `tests/test_games.py:105` | pass |  |
| [ ] | net.10 | test_games / test_whack_escape_game_over_guard_and_stick_target | `tests/test_games.py:122` | pass |  |
| [ ] | net.11 | test_games / test_idle_and_ignored_events_do_not_request_redraw | `tests/test_games.py:140` | pass |  |
| [ ] | net.12 | test_games / test_whack_supports_firmware_requiring_omitted_sprite_tint | `tests/test_games.py:148` | pass |  |
| [ ] | net.13 | test_games / test_runaway_callback_is_stopped | `tests/test_games.py:164` | pass |  |
| [ ] | net.14 | test_games / test_drawing_limit_is_enforced | `tests/test_games.py:171` | pass |  |

## display

| Done | ID | Test | Source | Today | Rust test |
| --- | --- | --- | --- | --- | --- |
| [ ] | display.1 | **page_cache**, whole target (3 checks) | `tests/page_cache_test.cpp` | pass |  |
| [ ] | display.2 | **dma_accumulator**, whole target (15 checks) | `tests/dma/dma_accumulator_test.cpp` | does not compile (old test, new cache code) |  |
| [ ] | display.3 | ui_cache / stationary_snapshots_match_translated_ui_and_keep_incoming_content_live | `tests/ui_cache.rs:74` | not run yet |  |
| [ ] | display.4 | ui_cache / rotation_replaces_old_native_pixels_then_resumes_incremental_rendering | `tests/ui_cache.rs:265` | not run yet |  |
| [ ] | display.5 | ui_cache / slide_end_repaints_the_whole_panel_over_the_last_composed_frame | `tests/ui_cache.rs:307` | not run yet |  |
| [ ] | display.6 | ui_gestures / navigation_focus_waits_for_first_input | `tests/ui_gestures.rs:179` | not run yet |  |
| [ ] | display.7 | ui_gestures / navigation_focus_resets_on_screen_changes_and_returning_to_pages | `tests/ui_gestures.rs:238` | not run yet |  |
| [ ] | display.8 | ui_gestures / menu_restores_selected_item_after_returning | `tests/ui_gestures.rs:276` | not run yet |  |
| [ ] | display.9 | ui_gestures / returning_to_stats_resets_menu_selection_and_scroll | `tests/ui_gestures.rs:321` | not run yet |  |
| [ ] | display.10 | ui_gestures / gameplay_input_bypasses_ui_focus_and_preserves_exit | `tests/ui_gestures.rs:351` | not run yet |  |
| [ ] | display.11 | ui_gestures / stats_double_press_defaults_to_menu_and_respects_none | `tests/ui_gestures.rs:389` | not run yet |  |
| [ ] | display.12 | ui_gestures / initial_focus_skips_disabled_controls_and_handles_empty_pages | `tests/ui_gestures.rs:413` | not run yet |  |
| [ ] | display.13 | ui_gestures / dual_axis_navigation_edits_values_and_changes_pages_without_wrapping | `tests/ui_gestures.rs:451` | not run yet |  |
| [ ] | display.14 | ui_gestures / keyboard_arrows_follow_rows_columns_and_footer_without_wrapping | `tests/ui_gestures.rs:519` | not run yet |  |
| [ ] | display.15 | ui_gestures / single_axis_edits_controls_then_returns_to_focus_navigation | `tests/ui_gestures.rs:580` | not run yet |  |
| [ ] | display.16 | ui_gestures / page_selector_reaches_every_settings_page_and_back | `tests/ui_gestures.rs:625` | not run yet |  |
| [ ] | display.17 | ui_gestures / modal_traps_focus_and_processing_blocks_activation | `tests/ui_gestures.rs:667` | not run yet |  |
| [ ] | display.18 | ui_gestures / navigation_continues_after_closing_a_dialog | `tests/ui_gestures.rs:745` | not run yet |  |
| [ ] | display.19 | ui_gestures / stick_opens_connects_and_deletes_boards | `tests/ui_gestures.rs:777` | not run yet |  |
| [ ] | display.20 | ui_gestures / single_axis_reaches_scrolled_menu_actions_and_every_keyboard_key | `tests/ui_gestures.rs:840` | not run yet |  |
| [ ] | display.21 | ui_gestures / reversing_swipes_cancels_page_and_menu_navigation | `tests/ui_gestures.rs:961` | not run yet |  |
| [ ] | display.22 | ui_gestures / dropdown_drag_does_not_select_and_next_tap_still_works | `tests/ui_gestures.rs:1037` | not run yet |  |

## power

| Done | ID | Test | Source | Today | Rust test |
| --- | --- | --- | --- | --- | --- |
| [ ] | power.1 | **wake_hold**, whole target (12 checks) | `tests/wake_hold_test.cpp` | pass |  |
| [ ] | power.2 | wake_hold / main (5) | `tests/wake_hold_test.cpp:154` |  |  |
| [ ] | power.3 | wake_hold / main: Main CPU uses the recorded verdict, never the later GPIO level or boot age. (2) | `tests/wake_hold_test.cpp:169` |  |  |
| [ ] | power.4 | **wake_sources_test**, whole target (26 checks) | `tests/wake_sources_test.cpp` | pass (also built as button_wake_sources_test for a board without PMU interrupt: 2 targets) |  |
| [ ] | power.5 | **wake_rtc_restore**, whole target (11 checks) | `tests/wake_rtc_restore_test.cpp` | pass |  |
| [ ] | power.6 | **charger_wake**, whole target (12 checks) | `tests/charger_wake_test.cpp` | pass |  |
| [ ] | power.7 | charger_wake / main: Status/fault/charge-completion interrupts cannot undo power-off on USB. (4) | `tests/charger_wake_test.cpp:41` |  |  |
| [ ] | power.8 | charger_wake / main: A detach records no power and sleeps; the subsequent insertion can wake. (5) | `tests/charger_wake_test.cpp:47` |  |  |
| [ ] | power.9 | charger_wake / main: Unpowered faults do not wake the remote or announce a charger connection. (2) | `tests/charger_wake_test.cpp:54` |  |  |
| [ ] | power.10 | **charger_init**, whole target (17 checks) | `tests/charger_init_test.cpp` | pass (3 targets) |  |
| [ ] | power.11 | charger_init / main: A healthy charger starts at once, with no added delay. (3) | `tests/charger_init_test.cpp:154` |  |  |
| [ ] | power.12 | charger_init / main: Failures followed by success configure the charger exactly once. (5) | `tests/charger_init_test.cpp:161` |  |  |
| [ ] | power.13 | charger_init / main: A dead bus or a wrong chip ID gives up after three attempts, still reporting an error so that power_management_init restarts the remote. (5) | `tests/charger_init_test.cpp:170` |  |  |
| [ ] | power.14 | charger_init / main: Boards that measure the battery with the ADC have no bus to retry. (2) | `tests/charger_init_test.cpp:180` |  |  |
| [ ] | power.15 | **early_wake**, whole target (35 checks) | `tests/early_wake_test.cpp` | pass |  |
| [ ] | power.16 | **charge_estimator**, whole target (31 checks) | `tests/charge_estimator_test.c` | pass |  |
| [ ] | power.17 | charge_estimator / main (18) | `tests/charge_estimator_test.c:31` |  |  |
| [ ] | power.18 | charge_estimator / main: Seed an old range not covered by the replacement battery's charge. (2) | `tests/charge_estimator_test.c:67` |  |  |
| [ ] | power.19 | charge_estimator / main: Repeated partial-to-full charges update the tail and retire untouched old ranges. (6) | `tests/charge_estimator_test.c:73` |  |  |
| [ ] | power.20 | **sleep_timer**, whole target (7 checks) | `tests/sleep_timer_test.c` | pass |  |
| [ ] | power.21 | test_charge_diagnostics / test_driver_faults_and_nonblocking_snapshot | `tests/test_charge_diagnostics.py:134` | pass (gcc only) |  |
| [ ] | power.22 | test_charge_diagnostics / test_source_detection_and_ir_compensation_options | `tests/test_charge_diagnostics.py:158` | pass (gcc only) |  |
| [ ] | power.23 | test_charge_diagnostics / test_about_rows_survive_current_visibility_changes | `tests/test_charge_diagnostics.py:167` | pass (gcc only) |  |
| [ ] | power.24 | test_charge_diagnostics / test_charge_current_ignores_failed_reads | `tests/test_charge_diagnostics.py:257` | pass (gcc only) |  |
| [ ] | power.25 | test_charge_estimator / test_console_reset_uses_guarded_worker | `tests/test_charge_estimator.py:189` | pass (gcc only) |  |
| [ ] | power.26 | test_charge_estimator / test_learning_and_adaptation | `tests/test_charge_estimator.py:201` | pass (gcc only) |  |
| [ ] | power.27 | test_charge_estimator / test_persistence_and_factory_reset | `tests/test_charge_estimator.py:211` | pass (gcc only) |  |
| [ ] | power.28 | test_charge_led / test_charging_override_and_restoration | `tests/test_charge_led.py:104` | pass (gcc only) |  |
| [ ] | power.29 | test_shipping_mode / test_shutdown_order_and_usb_recheck | `tests/test_shipping_mode.py:87` | pass (gcc only) |  |

## input

| Done | ID | Test | Source | Today | Rust test |
| --- | --- | --- | --- | --- | --- |
| [ ] | input.1 | **haptic_lifecycle**, whole target (4 checks) | `tests/haptic_lifecycle_test.cpp` | pass |  |
| [ ] | input.2 | **vehicle_alert**, whole target (10 checks) | `tests/vehicle_alert_test.c` | pass |  |
| [ ] | input.3 | **raise_detector**, whole target (16 checks) | `tests/raise_detector_test.c` | pass (also a target of tests/imu) |  |
| [ ] | input.4 | raise_detector / main: Booting on a table never flashes HBM. (1) | `tests/raise_detector_test.c:41` |  |  |
| [ ] | input.5 | raise_detector / main: Raise, hold still beyond the old 3-second table cutoff, then lower. (2) | `tests/raise_detector_test.c:46` |  |  |
| [ ] | input.6 | raise_detector / main: Hysteresis keeps the viewing state despite jitter around the old cutoff. (1) | `tests/raise_detector_test.c:54` |  |  |
| [ ] | input.7 | raise_detector / main: Pose detection has no dwell timer. Switch bounce is tested separately. (3) | `tests/raise_detector_test.c:61` |  |  |
| [ ] | input.8 | raise_detector / main: A same-orientation pickup with acceleration can arm the detector. (1) | `tests/raise_detector_test.c:71` |  |  |
| [ ] | input.9 | raise_detector / main: The bounded reading window expires and a stationary pose cannot retrigger. (2) | `tests/raise_detector_test.c:78` |  |  |
| [ ] | input.10 | raise_detector / main: Invalid, NaN and shock samples cannot enable HBM. (1) | `tests/raise_detector_test.c:84` |  |  |
| [ ] | input.11 | raise_detector / main: Short sensor outages keep HBM steady; sustained outages turn it off. (3) | `tests/raise_detector_test.c:96` |  |  |
| [ ] | input.12 | raise_detector / main: A gap does not fabricate pickup motion from a static face-up sample. (1) | `tests/raise_detector_test.c:108` |  |  |
| [ ] | input.13 | **movement_detector**, whole target (18 checks) | `tests/movement_detector_test.c` | pass (also a target of tests/imu) |  |
| [ ] | input.14 | movement_detector / main: Face-up on a charger, including small vibration, never emits movement. (1) | `tests/movement_detector_test.c:9` |  |  |
| [ ] | input.15 | movement_detector / main: A pickup with unchanged orientation triggers after two samples. (4) | `tests/movement_detector_test.c:12` |  |  |
| [ ] | input.16 | movement_detector / main: Rotation is movement too; neither a particular face nor gravity magnitude is required. (2) | `tests/movement_detector_test.c:18` |  |  |
| [ ] | input.17 | movement_detector / main: Fresh samples after an outage seed the baseline without waking. (2) | `tests/movement_detector_test.c:21` |  |  |
| [ ] | input.18 | movement_detector / main: One isolated spike and invalid samples cannot trigger wake. (9) | `tests/movement_detector_test.c:24` |  |  |
| [ ] | input.19 | **brightness_switch**, whole target (38 checks) | `tests/imu/brightness_switch_test.cpp` | pass (also a target of tests/imu) |  |
| [ ] | input.20 | brightness_switch / main: First change is immediate, even at startup; identical requests do nothing. (2) | `tests/imu/brightness_switch_test.cpp:18` |  |  |
| [ ] | input.21 | brightness_switch / main: Bounce both ways inside the window without changing the display. (3) | `tests/imu/brightness_switch_test.cpp:21` |  |  |
| [ ] | input.22 | brightness_switch / main: Returning to the original state leaves no delayed opposite change queued. (1) | `tests/imu/brightness_switch_test.cpp:25` |  |  |
| [ ] | input.23 | brightness_switch / main: A fresh request after the window applies immediately, with no pose dwell. (6) | `tests/imu/brightness_switch_test.cpp:27` |  |  |
| [ ] | input.24 | brightness_switch / main: A persistent opposite request is retried from the latest state at 500 ms; suppressed samples do not restart the bounce window. (2) | `tests/imu/brightness_switch_test.cpp:34` |  |  |
| [ ] | input.25 | brightness_switch / main: Entering a new Stats session resets the switch guard. (24) | `tests/imu/brightness_switch_test.cpp:39` |  |  |
| [ ] | input.26 | **input_router**, whole target (14 checks) | `tests/input_router_test.c` | pass (run by test_input_router.py) |  |
| [ ] | input.27 | input_router / main (2) | `tests/input_router_test.c:11` |  |  |
| [ ] | input.28 | input_router / main: Returning to Stats while holding Up cannot forward the navigation input. (12) | `tests/input_router_test.c:20` |  |  |
| [ ] | input.29 | test_input_router / test_neutral_handoff_and_navigation_repeat | `tests/test_input_router.py:12` | pass |  |

## console

| Done | ID | Test | Source | Today | Rust test |
| --- | --- | --- | --- | --- | --- |
| [ ] | console.1 | **console_boot**, whole target (5 checks) | `tests/console_boot_test.cpp` | pass |  |
| [ ] | console.2 | **settings_console**, whole target (117 checks) | `tests/settings_console_test.c` | pass |  |
| [ ] | console.3 | settings_console / test_allocation_failures (2) | `tests/settings_console_test.c:327` |  |  |
| [ ] | console.4 | settings_console / test_allocation_failures: Never return a partial schema that could silently hide settings. (6) | `tests/settings_console_test.c:340` |  |  |
| [ ] | console.5 | settings_console / test_input_record (4) | `tests/settings_console_test.c:365` |  |  |
| [ ] | console.6 | settings_console / test_input_record: A commit error can leave the new blob durable. It must still be a complete pair. (5) | `tests/settings_console_test.c:378` |  |  |
| [ ] | console.7 | settings_console / test_input_record: Truncated or future records must not overwrite the caller's defaults. (3) | `tests/settings_console_test.c:386` |  |  |
| [ ] | console.8 | settings_console / test_calibration_needed (4) | `tests/settings_console_test.c:395` |  |  |
| [ ] | console.9 | settings_console / test_records_and_pairing (19) | `tests/settings_console_test.c:418` |  |  |
| [ ] | console.10 | settings_console / test_records_and_pairing: A remap resets the moved axis, then the patch's own calibration wins. (13) | `tests/settings_console_test.c:448` |  |  |
| [ ] | console.11 | settings_console / test_records_and_pairing: A shorter list without a default keeps the index valid. (3) | `tests/settings_console_test.c:490` |  |  |
| [ ] | console.12 | settings_console / test_device_preferences (28) | `tests/settings_console_test.c:497` |  |  |
| [ ] | console.13 | settings_console / main: Optional mode permits the JS suite to consume actual firmware metadata. (26) | `tests/settings_console_test.c:565` |  |  |
| [ ] | console.14 | **radio/diagnostic**, whole target (22 checks) | `tests/radio/diagnostic_test.c` | pass |  |

## screens

| Done | ID | Test | Source | Today | Rust test |
| --- | --- | --- | --- | --- | --- |
| [ ] | screens.1 | **splash_boot**, whole target (8 checks) | `tests/splash_boot_test.cpp` | pass |  |
| [ ] | screens.2 | splash_boot / main: A slow radio keeps the splash up after its minimum timer has fired. (3) | `tests/splash_boot_test.cpp:74` |  |  |
| [ ] | screens.3 | splash_boot / main: A fast radio and early taps still cannot bypass the visible minimum. (2) | `tests/splash_boot_test.cpp:85` |  |  |
| [ ] | screens.4 | splash_boot / main: Finishing boot preserves the charger routing and ignores later exit requests. (3) | `tests/splash_boot_test.cpp:97` |  |  |
| [ ] | screens.5 | **charge_screen_state**, whole target (47 checks) | `tests/charge_screen_state_test.cpp` | pass |  |
| [ ] | screens.6 | **radio/keypad**, whole target (26 checks) | `tests/radio/keypad_test.cpp` | pass |  |
| [ ] | screens.7 | **radio/ui_operation**, whole target (44 checks) | `tests/radio/ui_operation_test.cpp` | pass |  |
| [ ] | screens.8 | test_extras_screen / test_confirmations_and_action_ownership | `tests/test_extras_screen.py:89` | pass (gcc only) |  |
| [ ] | screens.9 | test_stats_dimming / test_saved_mode_loading | `tests/test_stats_dimming.py:177` | fails to compile (old stub lacks INPUT_ACTION_STICK_LEFT/RIGHT) |  |
| [ ] | screens.10 | test_stats_dimming / test_stats_lifecycle_with_and_without_imu | `tests/test_stats_dimming.py:222` | fails to compile (old stub lacks INPUT_ACTION_STICK_LEFT/RIGHT) |  |

## tools

| Done | ID | Test | Source | Today | Rust test |
| --- | --- | --- | --- | --- | --- |
| [ ] | tools.1 | test_cmake_inputs / test_legacy_cache_is_invalidated | `tests/test_cmake_inputs.py:31` | pass |  |
| [ ] | tools.2 | test_cmake_inputs / test_unchanged_definitions_keep_cache | `tests/test_cmake_inputs.py:36` | pass |  |
| [ ] | tools.3 | test_cmake_inputs / test_removed_source_entry_invalidates_even_with_preserved_timestamp | `tests/test_cmake_inputs.py:41` | pass |  |
| [ ] | tools.4 | test_cmake_inputs / test_added_and_deleted_manifests_change_fingerprint | `tests/test_cmake_inputs.py:48` | pass |  |
| [ ] | tools.5 | test_cmake_inputs / test_arguments_change_fingerprint | `tests/test_cmake_inputs.py:57` | pass |  |
| [ ] | tools.6 | test_cmake_inputs / test_header_preparer_changes_invalidate_staged_headers | `tests/test_cmake_inputs.py:61` | pass |  |
| [ ] | tools.7 | test_cmake_inputs / test_non_build_files_do_not_invalidate | `tests/test_cmake_inputs.py:71` | pass |  |
| [ ] | tools.8 | test_cmake_inputs / test_fresh_build_needs_no_invalidation | `tests/test_cmake_inputs.py:77` | pass |  |
| [ ] | tools.9 | test_cmake_inputs / test_sdk_change_refreshes_bootloader_even_after_app_reconfigured | `tests/test_cmake_inputs.py:80` | pass |  |
| [ ] | tools.10 | test_cmake_inputs / test_missing_bootloader_cache_also_invalidates_its_api_reply | `tests/test_cmake_inputs.py:105` | pass |  |
| [ ] | tools.11 | test_cmake_inputs / test_missing_sdkconfig_does_not_touch_build_artifacts | `tests/test_cmake_inputs.py:116` | pass |  |
| [ ] | tools.12 | test_firmware_boundaries / test_current_architecture_passes | `tests/test_firmware_boundaries.py:29` | pass |  |
| [ ] | tools.13 | test_firmware_boundaries / test_driver_cannot_reach_application_settings | `tests/test_firmware_boundaries.py:32` | pass |  |
| [ ] | tools.14 | test_firmware_boundaries / test_public_header_cannot_leak_private_dependency | `tests/test_firmware_boundaries.py:36` | pass |  |
| [ ] | tools.15 | test_firmware_boundaries / test_component_cannot_include_another_implementation | `tests/test_firmware_boundaries.py:40` | pass |  |
| [ ] | tools.16 | test_firmware_boundaries / test_unregistered_source_is_rejected | `tests/test_firmware_boundaries.py:44` | pass |  |
| [ ] | tools.17 | test_firmware_boundaries / test_unregistered_application_source_is_rejected | `tests/test_firmware_boundaries.py:48` | pass |  |
| [ ] | tools.18 | test_firmware_boundaries / test_dependency_cycle_is_rejected | `tests/test_firmware_boundaries.py:52` | pass |  |
| [ ] | tools.19 | test_firmware_boundaries / test_connection_globals_cannot_return | `tests/test_firmware_boundaries.py:58` | pass |  |
| [ ] | tools.20 | test_firmware_boundaries / test_settings_globals_cannot_return | `tests/test_firmware_boundaries.py:62` | pass |  |
| [ ] | tools.21 | test_firmware_boundaries / test_telemetry_globals_cannot_return | `tests/test_firmware_boundaries.py:66` | pass |  |
| [ ] | tools.22 | test_firmware_boundaries / test_pairing_cannot_reach_slint | `tests/test_firmware_boundaries.py:70` | pass |  |
| [ ] | tools.23 | test_firmware_boundaries / test_worker_cannot_include_generated_slint | `tests/test_firmware_boundaries.py:74` | pass |  |
| [ ] | tools.24 | test_firmware_boundaries / test_worker_cannot_reach_screen_implementation | `tests/test_firmware_boundaries.py:78` | pass |  |
| [ ] | tools.25 | test_firmware_boundaries / test_panel_cannot_reach_presentation | `tests/test_firmware_boundaries.py:82` | pass |  |
| [ ] | tools.26 | test_firmware_boundaries / test_renderer_cannot_own_screen_lifecycle | `tests/test_firmware_boundaries.py:86` | pass |  |
| [ ] | tools.27 | test_pages_publish / test_root_deploy_preserves_previews_and_domain | `tests/test_pages_publish.py:12` | pass |  |
| [ ] | tools.28 | test_pages_publish / test_preview_replacement_cleanup_and_immutable_release | `tests/test_pages_publish.py:25` | pass |  |
| [ ] | tools.29 | test_pages_publish / test_rejects_path_escape_and_nonstatic_artifacts | `tests/test_pages_publish.py:41` | pass |  |
| [ ] | tools.30 | test_pages_publish / test_pr_revision_paths_replace_old_builds_and_keep_a_landing_page | `tests/test_pages_publish.py:52` | pass |  |
| [ ] | tools.31 | test_simulator_visuals / test_reports_identical_changed_resized_added_and_removed | `tests/test_simulator_visuals.py:14` | pass |  |
| [ ] | tools.32 | test_simulator_visuals / test_tolerance_and_alpha_changes | `tests/test_simulator_visuals.py:34` | pass |  |
| [ ] | tools.33 | test_slint_codegen / test_private_font_changes_do_not_change_public_api | `tests/test_slint_codegen.py:10` | pass |  |
| [ ] | tools.34 | test_slint_codegen / test_preserves_all_declaration_types_and_bounds | `tests/test_slint_codegen.py:20` | pass |  |
| [ ] | tools.35 | test_slint_codegen / test_rejects_public_inline_resource_references | `tests/test_slint_codegen.py:29` | pass |  |
| [ ] | tools.36 | test_slint_codegen / test_preserves_unicode_in_public_api | `tests/test_slint_codegen.py:36` | pass |  |
| [ ] | tools.37 | test_slint_codegen / test_rejects_unrecognized_generator_output | `tests/test_slint_codegen.py:43` | pass |  |
| [ ] | tools.38 | test_slint_codegen / test_flash_requires_constant_initialization_and_preserves_runtime_code | `tests/test_slint_codegen.py:58` | pass |  |
| [ ] | tools.39 | test_slint_codegen / test_unknown_font_definition_fails_instead_of_silently_using_ram | `tests/test_slint_codegen.py:65` | pass |  |
| [ ] | tools.40 | test_slint_codegen / test_unknown_generator_slice_fails_instead_of_silently_using_ram | `tests/test_slint_codegen.py:69` | pass |  |
| [ ] | tools.41 | test_slint_codegen / test_no_font_definitions_is_unchanged | `tests/test_slint_codegen.py:73` | pass |  |
| [ ] | tools.42 | test_slint_fonts / test_wordmark_has_its_exact_size_and_letters_on_every_panel | `tests/test_slint_fonts.py:16` | pass |  |
| [ ] | tools.43 | test_slint_fonts / test_compiler_embeds_pixels_for_each_wordmark_letter | `tests/test_slint_fonts.py:25` | pass |  |
| [ ] | tools.44 | test_slint_headers / test_bounds_peers_in_staged_headers_without_editing_download | `tests/test_slint_headers.py:12` | pass (gcc only) |  |
| [ ] | tools.45 | test_slint_headers / test_firmware_searches_the_staged_headers | `tests/test_slint_headers.py:35` | pass (gcc only) |  |
| [ ] | tools.46 | test_slint_headers / test_expired_control_blocks_are_bounded_without_model_notifications | `tests/test_slint_headers.py:42` | pass (gcc only) |  |
| [ ] | tools.47 | test_slint_headers / test_rejects_changed_pinned_model_header | `tests/test_slint_headers.py:89` | pass (gcc only) |  |
| [ ] | tools.48 | simulator.py test / every UiState callback is handled without a panic | `simulator/main.rs:1066` | not run yet |  |
| [ ] | tools.49 | simulator.py test / extras, games and about navigation | `simulator/main.rs:1087` | not run yet |  |
| [ ] | tools.50 | simulator.py test / charge telemetry, label and current | `simulator/main.rs:1097` | not run yet |  |
| [ ] | tools.51 | simulator.py test / dimming label cycle | `simulator/main.rs:1114` | not run yet |  |
| [ ] | tools.52 | simulator.py test / connect and disconnect | `simulator/main.rs:1120` | not run yet |  |
| [ ] | tools.53 | simulator.py test / speed text rounding and MPH | `simulator/main.rs:1130` | not run yet |  |
| [ ] | tools.54 | simulator.py test / Wi-Fi keypad cycling, delete, name then password | `simulator/main.rs:1141` | not run yet |  |
| [ ] | tools.55 | simulator.py test / Boards list actions by touch (verify_boards_actions) | `simulator/main.rs:917` | not run yet |  |
| [ ] | tools.56 | simulator.py test / display test page colours, rings, contrast, exit (verify_display_test) | `simulator/main.rs:719` | not run yet |  |
| [ ] | tools.57 | simulator.py test / 14 screens and the controls window render | `simulator/main.rs:1182` | not run yet |  |
| [ ] | tools.58 | simulator_browser_test.py (whole script) | `tests/simulator_browser_test.py` | not run: needs Playwright and a browser |  |
| [ ] | tools.59 | simulator_publish / publishes the current PR and skips a superseded revision | `tests/simulator_publish_test.cjs:28` | pass |  |
| [ ] | tools.60 | simulator_publish / rejects forged release payloads and tag SHA mismatches | `tests/simulator_publish_test.cjs:42` | pass |  |
| [ ] | tools.61 | simulator_publish / closed PR cleanup uses the trusted event number | `tests/simulator_publish_test.cjs:55` | pass |  |
| [ ] | tools.62 | simulator_publish / release reporting preserves existing notes and replaces its own footer | `tests/simulator_publish_test.cjs:62` | pass |  |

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
