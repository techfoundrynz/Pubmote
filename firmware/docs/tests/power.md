# Tests of the power area

"screens" is `crates/screens/tests`, "services" is `crates/services/tests`, "core" is `crates/core/tests`, "drivers" is `crates/drivers/tests`. PM is `power_management_test.rs` in services,
WS is `wake_sampler_test.rs` in services.

| Id | Old test | Rust test | Notes |
| --- | --- | --- | --- |
| power.1, .2 | `wake_hold_test.cpp` | WS: `only_a_hold_of_500_ms_is_confirmed`, `prepare_arms_only_valid_buttons` | Runs the encoded words in a ULP simulator |
| power.3 | wake_hold / recorded verdict | WS: `result_and_finish`; PM: `button_wake_needs_a_confirmed_verdict` | |
| power.4 | `wake_sources_test.cpp`, both builds | PM: `wake_sources_with_pmu_int`, `wake_sources_without_pmu_int`, `control_pins_are_held_during_sleep_and_released_at_boot` | |
| power.5 | `wake_rtc_restore_test.cpp` | WS: `restore_connects_the_input_before_the_hold_ends` | |
| power.6 to .9 | `charger_wake_test.cpp` | PM: `only_a_new_cable_wakes_the_remote` | |
| power.10 to .13 | `charger_init_test.cpp`, SY6970 and AXP2101 | services `charger_init_test.rs`: `sy6970`, `axp2101` | Also: the UI gets a copy without waiting (`the_ui_gets_a_snapshot_without_waiting`) |
| power.14 | charger_init / ADC | services `charger_init_test.rs`: `adc` | |
| power.15 | `early_wake_test.cpp` | PM: `rejected_wakes_go_back_to_sleep_before_the_charger_starts`; drivers `sy6970_test.rs`: `wake_probe_only_reads_the_status_and_fault_registers` | |
| power.16 to .19, .26 | `charge_estimator_test.c` | core `charge_estimator_test.rs`: `learning_and_adaptation` | |
| power.20 | `sleep_timer_test.c` | services `sleep_timer_test.rs`: `a_cancelled_or_rearmed_timer_never_shuts_down` | |
| power.21 | test_driver_faults_and_nonblocking_snapshot | drivers `sy6970_test.rs`: `driver_faults_and_snapshot`, `shipping_mode_refusals_and_register`; services `charger_init_test.rs`: `the_ui_gets_a_snapshot_without_waiting` | |
| power.22 | test_source_detection_and_ir_compensation_options | drivers `sy6970_test.rs`: same name without "test_" | |
| power.23 | test_about_rows_survive_current_visibility_changes | screens `screen_texts.rs`: `charger_rows_equal_the_cpp_screen` | Area screens. Compares the texts; that the rows survive a change is for that area to check |
| power.24 | test_charge_current_ignores_failed_reads | drivers `sy6970_test.rs`: same name without "test_" | |
| power.25 | test_console_reset_uses_guarded_worker | services `charge_time_test.rs`: `console_reset_uses_the_guarded_worker` | With the real console, radio session and NVS |
| power.27 | test_persistence_and_factory_reset | services `charge_time_test.rs`: `persistence_and_factory_reset` | With the real queue and NVS |
| power.28 | `test_charge_led.py` | core `led_test.rs`: `charging_override_and_restoration` | Area input |
| power.29 | `test_shipping_mode.py` | PM: `shipping_mode_shutdown_order_and_usb_recheck` | |
| screens.5 | `charge_screen_state_test.cpp` | core `charge_screen_state_test.rs`: `charge_screen_state` | |

## New tests

- drivers `pmu_trace_test.rs`: every register access of both chargers, in 24 runs with random chip answers and failures, equals the C++ driver with
  XPowersLib. The trait has no time limits, so `time_limits` in `sy6970_test.rs` checks those.
- core `charge_estimator_test.rs`: `random_curves_match_c`, `blob_has_the_c_struct_layout`.
- WS: `program_is_what_the_idf_assembler_makes`, `pad_registers_are_those_of_the_idf`, `stub_starts_the_program_only_after_a_button_wake`.
- core `wake_test.rs`: why the remote woke up.
- core `battery_test.rs` and five tests in PM: the empty battery on boards without a cutoff. Lasting low voltage, one low reading, repeated dips, failed
  readings, a cable, a computer on USB, a ride, the saves before sleep, and boards with a cutoff as before.
- PM: the power task, start-up, the empty battery with the SY6970, the 10 s hold, the 200 ms settle time of the charger interrupt, and the wait for saves.

The golden files come from `tests/tools/{power_golden.py, charge_estimator_golden.c, pmu_golden.cpp, ulp_golden.c, rtc_pads_golden.c}`.
