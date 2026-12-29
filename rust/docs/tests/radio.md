# Tests of the radio area

"core" is `crates/core/tests`, "control" is `crates/control/tests`, "services" is `crates/services/tests`, "settings" is `crates/settings/tests`.
"golden" is `tests/golden/radio`. `python tests/tools/radio_golden.py` compiles the C sources with MSVC and writes these files. The tests only read them.
Bluetooth tests use the real `trouble-host` on a simulated controller and board (`control/tests/ble_sim`).

The ids are those of `docs/TESTS.md`.

| Id | Old test | Rust test | Notes |
| --- | --- | --- | --- |
| radio.1 | `commands_test.c`: telemetry, wrong secret, wrong length, disconnected | control `commands_test.rs`: `board_telemetry` | A NULL packet is an empty one here |
| radio.1 | `commands_test.c`: `stats_utilization` | `utilization_is_the_highest_magnitude` | |
| radio.2, .3 | `protocol_test.c`: test_encoding | core `protocol_test.rs`: `encoding` | NULL arguments do not exist |
| radio.4 to .6 | `protocol_test.c`: test_decoding | core `protocol_test.rs`: `board_data`, `receiver_version`, `pairing` | All 256 duty values and all 65,536 speeds |
| radio.7 | `pairing_test.c` | control `pairing_test.rs`: `pairing_steps` | With the real connection and settings state |
| radio.8 | `ble_test.c`: 60 bytes in 4 writes, one callback | control `ble_test.rs`: `sends_a_packet_in_parts_and_reports_it_once` | |
| radio.8 | the link changes between two parts, or during a single one | `parts_for_an_old_link_are_dropped` | Changed: the parts are queued together, so the change can only come before they are sent |
| radio.8 | a send inside a send | none | The first packet of `ble_task` can go out in the middle of a send of `Control`. The host runs both on one thread, so only a review checked this |
| radio.8 | shutdown during a send | `a_failed_stop_can_be_repeated`, `sending_fails_without_a_link_and_reports_it` | A stop during a send cannot happen, sending does not wait |
| radio.8 | a refused write keeps a newer link | `full_buffers_fail_at_once_and_drain_later`, `parts_for_an_old_link_are_dropped` | |
| radio.8 | notifications of an old session, of the current one | `sets_a_link_up_in_the_order_of_the_c_code`, `recovers_from_a_disconnect_at_every_stage` | A new link has a new client, so an old answer cannot reach it |
| radio.8 | the host does not stop three times, then does | `a_failed_stop_can_be_repeated` | One time limit of 5 s in place of three tries |
| radio.8 | the host stops at the third try; `nimble_port_deinit` fails once | none | Both were calls of NimBLE. The controller is dropped, which cannot fail |
| radio.8 | the RSSI task does not end | `a_silent_rssi_never_delays_sending`, `a_failed_stop_can_be_repeated` | No task of its own any more |
| radio.8 | the send lock is held during the stop | none | The lock is only taken without waiting |
| radio.8 | `comms_select_driver` after a failed stop | `a_failed_stop_can_be_repeated` | |
| radio.9 | `wifi_test.c` | [net.md](net.md) | |
| radio.10 | `radio_session_test.c`: both transports, connected, not connected, no reconnect wanted, double begin and end | services `radio_session_test.rs`: `hands_the_radio_over_and_back` | With the real tasks and drivers, not with stubs |
| radio.10 | begin fails at stop-manager, stop-tx, stop-rx | `a_worker_that_hangs_keeps_the_radio` | |
| radio.10 | begin fails at prepare, wifi-init | `a_failed_begin_can_be_undone` | |
| radio.10 | end fails at wifi-stop, comms-init | `a_failed_end_can_be_repeated` | |
| radio.10 | end fails at start-rx, start-tx, start-manager | none | These starts cannot fail, the tasks and queues are static |
| radio.10 | a Wi-Fi driver left behind | `frees_a_driver_that_was_left_behind` | |
| radio.11 | `espnow_test.c`: failed teardown and retry | control `espnow_test.rs`: `a_failed_stop_refuses_a_start_until_a_retry_works` | |
| radio.11 | hand-over to Wi-Fi | `hands_the_wifi_driver_over` | |
| radio.11 | channels 0 to 15, a refused channel | `starts_on_the_saved_channel_or_1` | |
| radio.11 | no channel functions | `starts_on_channel_1_without_a_saved_one` | |
| radio.12 | `test_radio.py` | none | It only built and ran the C programs |
| input.2 | `vehicle_alert_test.c` | services `input_services_test.rs`: `vehicle_alerts` | See [input.md](input.md) |
| store.2, .4 | `state_test.cpp`: the statistics | control `stats_test.rs`: `notifications_and_reset`, `concurrent_snapshots` | The settings part is in [store.md](store.md) |

## New tests

| Rust test | What it checks |
| --- | --- |
| core `radio_codec_golden_test.rs` | 6,521 lines of golden `codec.txt`: every packet format, VESC framing and command, with valid, random and damaged input |
| core `connection_test.rs` | `Disconnected` is final, and the time limits are exact |
| control `radio_timeline_test.rs` | 26 scenarios with random packets, losses and user actions: every packet, state and log line with its tick, against golden `timeline.txt`. The stick values are put in after the ADC, because no ADC reading gives them. The 27 calls to the pairing page are left out; `pairing_test.rs` checks them |
| control `stick_to_board_test.rs` (5) | From the ADC voltage to the ESP-NOW bytes with the real tasks: menus send neutral, a failed ADC repeats the last value for 200 ms and then sends neutral, each axis for itself, nothing is sent when disconnected |
| control `ble_test.rs`, the other tests | Order of the setup, packet sizes, notifications in any pieces, losses at each stage, delays, scan, many starts, a link without the write characteristic, the order after a stall |
| control `ble_filter_test.rs` (7) | What the filter drops, corrects and reports; the crash of `trouble-host` without it |
| control `radio_fuzz_test.rs` (2) | Random packets and a hostile board. Longer: `PM_FUZZ_SECONDS=100` |
