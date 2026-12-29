# Tests of the store area

"services" is `crates/services/tests`, "settings" is `crates/settings/tests`, "hal" is `crates/hal/tests`, "storage" is `crates/storage/tests`.

| Id | Old test | Rust test | Notes |
| --- | --- | --- | --- |
| store.1 | `tests/state_test.cpp` | settings `settings_state.rs` | |
| store.2 | state / test_notifications_and_reset | settings `settings_state.rs`: `notifications_and_reset` | Without the check for a null callback, which Rust cannot express |
| store.3 | state / test_settings_and_pairing | settings `settings_state.rs`: `settings_and_pairing`, `calibration_and_imu_limits` | A rotation that is out of range cannot be written in Rust. The test checks the conversion of the number instead |
| store.4 | state / test_concurrent_snapshots | settings `settings_state.rs`: `concurrent_snapshots` | |
| radio.7 | `tests/pairing_test.c`, settings part | settings `settings_state.rs`: `settings_and_pairing`; services `settings_save.rs` | The pairing protocol belongs to the radio area |
| net.3 | test_games / test_shipping_packages_have_valid_metadata_and_size | storage `game_store.rs`, same name | Also installs each package and reads it back |
| console.7 | settings_console / test_input_record: truncated or future records | services `settings_save.rs`: `truncated_and_future_input_records_are_not_used` | The rest of `test_input_record` is in services `settings_console.rs` |
| console.8 | settings_console / test_calibration_needed | services `settings_save.rs`: `calibration_needed` | |

## New tests

The golden files hold the answers of the original C or C++ code. The tools that made them are in `tests/tools`. They need a C compiler, the
tests do not.

| Rust test | What it checks |
| --- | --- |
| hal `nvs.rs`: `same_answers_and_flash_content_as_esp_idf` | 14,876 commands on NVS. After each one the error code, the value, the number of flash operations and the checksum of the whole partition are those of ESP-IDF. Contains full partitions, large blobs, corrupt bytes and power losses. Tool: `nvs_ref` |
| hal `nvs.rs`: `power_loss_during_an_update` | The power fails at every flash operation of an update. Other keys, the Wi-Fi driver's values and the radio calibration stay |
| hal `nvs.rs`: `names_have_at_most_15_characters` | The error for longer keys and namespaces |
| hal `flash.rs`, 5 tests | Partition table, limits and error codes; 275 contents of `otadata` give the same boot choice and the same new content as ESP-IDF. Tool: `ota_ref` |
| storage `fs.rs`: `same_answers_and_flash_content_as_the_c_library` | 7,815 commands on LittleFS, compared like NVS with the C library that the C++ firmware uses. Contains an image of `mklittlefs`, power losses, corrupt blocks, a full partition and worn directories. Tool: `lfs_ref` |
| services `game_console.rs` | Installs a shipping game through the console task, with the commands of `install_game.py` |
| storage `game_store.rs`, 8 tests | Metadata rules, every rule of the `game` command, an image of `install_game.py --build-fs`, a full partition, flash errors, and a power loss at every flash operation of an update |
| services `settings_golden.rs` | 2,722 commands on the settings. Only in a run for Pingumote, whose pins are in the recorded data. Result, log lines, settings in RAM and the bytes of the NVS partition are those of the C++ code. Contains values of other versions, a full partition and power losses. Tool: `settings_ref` |
| services `settings_save.rs`, 10 tests | A store without a version loads completely, unknown choices, saving on `Worker`, `settings_flush`, failed saves, Wi-Fi strings, saved text is never logged |

## Longer runs

The same tests read other scripts from `NVS_SCRIPTS`, `LFS_SCRIPTS` and `SETTINGS_SCRIPTS`. Each generator explains how to make them. These
runs passed once; their scripts are not in the repository:

| Test | Commands |
| --- | ---: |
| NVS | 188,557 and, before `settings_ver` was added, 196,867 |
| LittleFS, 6 seeds | about 700,000 |
| Settings | about 117,000 |
