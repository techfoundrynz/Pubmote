# Tests of the network area

"net" is `crates/net/tests`, "core" is `crates/core/tests`.

| Id | Old test | Rust test | Notes |
| --- | --- | --- | --- |
| radio.9 | `tests/radio/wifi_test.c`: scan merges names, strongest first seen | net `wifi.rs`: `scan_merges_access_points_with_one_name` | |
| radio.9 | 40 records at most | `scan_takes_40_records_at_most` | |
| radio.9 | No memory for the records or the result | - | Allocation failure restarts the Rust firmware. The list of the driver is freed in all other failures: `failed_scans_free_the_list_and_the_radio` |
| radio.9 | Empty scan | `scan_without_networks` | |
| radio.9 | Failed start, count and records | `failed_scans_free_the_list_and_the_radio` | |
| radio.9 | Second scan, scan during a join, join while the radio is busy | `one_scan_at_a_time`, `join_waits_one_second_for_the_radio`, `one_join_at_a_time` | |
| radio.9 | Join stops a scan | `join_stops_a_running_scan` | |
| radio.9 | Join timeout | `join_gives_up_after_30_s` | |
| radio.9 | Scan before the start | `nothing_works_before_the_start` | |
| radio.9 | Full length of name and password, empty name, open network | `join_checks_the_lengths` | The security threshold itself is in the device code: compiled, not tested |
| radio.9 | Cancel before, during and together with the address | `cancelled_join_disconnects_at_once`, `cancel_while_the_join_waits_for_the_radio`, `cancel_wins_over_a_connection_made_at_the_same_time` | Dropping the join is the cancel |
| net.1 | `tests/radio/ota_test.c`: good update | net `update.rs`: `installs_an_image` | The fake flash holds the real bytes |
| net.1 | Cancel at each question, refused last step | `cancel_at_every_question`, `refused_last_step` | |
| net.1 | Read timeout, incomplete data, read error | `broken_downloads` | |
| net.1 | Failed check, failed boot selection | `broken_downloads`, `flash_errors` | |
| net.1 | Redirects, too many redirects, bad status | `redirects`, `bad_status` | |
| net.1 | Image larger than the slot | `image_too_large` | |
| net.1 | Unknown length, whole body with the headers | `unknown_length`, `whole_image_together_with_the_headers` | |
| net.2 | `tests/radio/ota_gate_test.cpp` | core `update_test.rs`: `leaving_and_the_last_step_exclude_each_other` | |

`radio_session_test.c`, `espnow_test.c` and `ble_test.c` belong to the radio area.

## New tests

| Rust test | What it checks |
| --- | --- |
| core `update_test.rs` | Addresses of release files, the release list, versions like `sscanf`, progress texts, which releases are offered |
| net `wifi.rs`, the other tests | Six refusals, reconnect after 5 s, start, stop and failures of both, a lost scan |
| net `http.rs` | Request bytes, URLs, every way to cut a response into pieces, chunks, redirects, bad headers |
| net `tls.rs` | Against the unmodified rustls with ring: all cipher suites, groups and key types; wrong name, unknown issuer, self-signed, damaged records, cut and silent connections, more than eight intermediates; reference counts stay under 512 bytes |
| net `src/tls/verify.rs` | Dates of certificates; a chain with 29 dates costs one signature check |
| storage `image.rs`: `other_jobs_run_during_the_check` | The image check leaves room for other jobs on `Worker` |
| net `rsa.rs` | Our signature check against the `rsa` crate: all sizes and hashes, each byte changed, forged padding, odd keys, all public roots |
| net `ip.rs` | DHCP, DNS and TCP with a simulated router, time limits, one update from the release list to the boot selection, a network that disappears |
| `crates/screens/tests/network_screens.rs` | Both screens with the real radio hand-over, station, IP stack, TLS and image check. Only the radio, the access point and the server are simulated |
| net `real_network.rs` | Against the public servers, read only: the release list, a release file with its redirect, and the newest release into the fake flash. Off by default: `cargo test -p pm-net --test real_network -- --ignored` |
