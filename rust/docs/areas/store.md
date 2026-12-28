# Flash, NVS, LittleFS, settings and games

## Where things are

| Code | C++ |
| --- | --- |
| `hal/src/flash.rs`, `hal/src/{esp,host}/flash_io.rs` | `esp_flash`, `esp_partition`, OTA selection of `app_update` |
| `hal/src/nvs_flash`, `hal/src/{esp,host}/nvs.rs` | `nvs_flash` of ESP-IDF |
| `storage/src/littlefs` | littlefs 2.11 in `joltwallet/littlefs` 1.23.4 |
| `storage/src/fs.rs` | `esp_littlefs`, for the one partition we have |
| `storage/src/game_store.rs`, `app/src/modules/game_store.rs` | `modules/game_store` |
| `core/src/settings_types.rs`, `app/src/modules/{settings_state,settings_store}.rs` | `modules/settings`, `modules/settings_store` |
| `app/src/remote/{settings,input_settings}.rs` | `src/remote/{settings,input_settings}.c` |

NVS and the partition table are in `pm-hal`, because the radio driver there keeps its calibration in NVS.

## Tasks

| Task | Executor | Starts | Job |
| --- | --- | --- | --- |
| `settings::settings_save_task` | `Worker` | `tasks::start_executors` | Writes the pairing data that `save_pairing_data` left |

- `save_pairing_data` changes RAM, logs and returns. It never waits, so `Control` can call it. The values are those at the time of the call.
  Two requests before the task runs become one write of the newer values.
- `settings_flush().await` ends when every save requested before is in flash. Wait for it before deep sleep, a restart or an erase. It needs a
  running `Worker`, so do not use it in the early wake check at boot.
- Everything else that writes (`save_device_settings`, `save_wifi_*`, `save_input_calibration`, `settings_replace_pairing`, `game_command`)
  blocks and returns its result. Call it through `exec::on_worker`.
- Getters only copy RAM, but `get_wifi_ssid` and `get_wifi_password` read NVS, as in C++.

## Flash and time

During an erase or write no core can read flash or PSRAM. `esp_hal` turns the caches off, holds the other core in internal RAM and masks the
interrupts of both cores.

| Operation | Both cores stop for |
| --- | --- |
| Read or write, up to 512 bytes at a time | about 0.1 ms, write up to 1 ms |
| Erase of one 4 KB sector | 45 ms typical, 400 ms at most (usual data sheet values; not measured) |

- The C++ firmware stops both cores for the same time: ESP-IDF turns the caches off too. Transmitting stops as well, since its code is not
  in internal RAM. **The difference:** in ESP-IDF, interrupt handlers in internal RAM keep running, and those of Wi-Fi and Bluetooth are
  there. In Rust they wait.
- Erases are as rare as in C++. NVS and LittleFS do the same flash operations in the same order: the tests count them. A saved setting is one
  32-byte entry or a few, and NVS erases one sector when a page of 126 entries is full.
- The stack of the caller must be in internal RAM. The flash code checks this and panics, as ESP-IDF does. A flash operation needs about 1 KB
  of stack, NVS about 2 KB, LittleFS about 3 KB. These are estimates. Buffers can be anywhere.

## Why our own NVS

`esp-nvs` 0.6.3 is a good crate, and its handling of power losses is in places better than ESP-IDF's. We read it but did not run it. It has its
own error types and its own order of writes and repairs. So a partition would not get the same bytes as from ESP-IDF, and only a
comparison of contents would be possible. Our port follows the ESP-IDF source, so a test can compare every byte and error after every
command.

ESP-IDF 6.1.1 changes 6 files of `nvs_flash` against 6.1: comments, a check for a null handle, open handles when a partition is closed, and
encryption. Nothing in the format, and nothing we use.

## Why our own LittleFS

`littlefs-rust` 0.1.0 (`littlefs-rust-core`) failed the comparison with the C library. We found by test or reading:

- It never writes the forward checksum tag of disk version 2.1. The file system stays readable, but the check for a cut-off write is
  missing.
- Closing a file after a failed write returns before the file leaves the list of open files. The list then points to freed memory.
- `sync` on a file with an earlier error reports success.
- It relies on arithmetic that wraps around, and panics in a debug build.
- A search hint stops at the end of the numbers instead of wrapping around, which can end in an endless loop.
- It uses the cache differently in some writes, does extra checkpoints and lacks a flag that marks unsaved files.

`littlefs2-pure` 0.3.0 is withdrawn from crates.io and uses a move state of its own. So `storage/src/littlefs` is a new port of the C code
without `unsafe`. Its licence is `storage/src/littlefs/LICENSE.md` (BSD).

## Differences from the C++ firmware

- After replacing the list of boards from the console, the reply can come before the radio has switched. The radio session does the switch, so
  it cannot collide with a hand-over to Wi-Fi.
- `save_pairing_data` has no result. All callers ignored it, except the console command, which still gets the error.
- A stored choice that this version does not know, only possible after a downgrade: C++ uses the number unchecked. Rust uses the choice that
  looks the same to the user: no rotation, no auto off, Celsius, kilometers, no start-up sound, percent, duty cycle, no double press, pocket
  mode on, dimming off, LED on. The stored number stays until the next save. Small remainder: C++ shows nothing for an unknown second stat, and plays
  game sounds with an unknown start-up sound.
- A `paired_devices` record shorter than 80 bytes: C++ uses random stack memory for the rest, Rust zeros. No version wrote one.
- The 4 unused bytes of each paired device: C++ keeps what was there, Rust writes zeros. Nobody reads them.
- The list of games reads only the first 256 bytes of each file. C++ reads up to 128 KB of each for the same result. A game with a damaged end
  now shows in the list and fails when started.
- When littlefs finds contradictions that stop the C++ firmware with a failed assertion, the Rust firmware unmounts and reports an error.
- The error and warning lines that littlefs itself logs are missing.
- A stored string that is not UTF-8 reads with replacement characters.

## Bugs in the C++ firmware

All of them are ported as they are, unless noted.

- **The log contains the Wi-Fi password in plain text.** `nvs_read_str` logs every value it reads ("Read done, value = ..."), and the
  diagnostic log can be exported.
- **ESP-IDF can lose a blob when the power fails.** If it fails after the index of the new blob is complete and before the old index is erased, the
  next start erases both. That is one short moment of each save, between two writes. The paired boards, or the pins and stick calibration,
  are then back to their defaults. Shown with the original library, also in 6.1.1. Numbers and strings are safe. A repair is possible
  without a change of the format: keep the newer of the two at the start. `esp-nvs` does it that way.
- After a downgrade, one unknown choice makes every save of the preferences fail (`ESP_ERR_INVALID_ARG`). Not so in Rust, because the
  unknown value is replaced when it is read.
- `mklittlefs` of PlatformIO writes disk version 2.0. After the first write by either firmware, it cannot read the partition any more. The C++
  firmware behaves the same. Both firmwares read its images.
- littlefs: after a power loss while a directory moves, the directory can be missing until the next write repairs it. The mount of
  the game store writes when that happens, so it does not show.

## Not tested, or uncertain

- Nothing ran on the device. The hal parts for the device only compile.
- Compared with the C library of littlefs and the ESP-IDF code on a PC, not with a dump of a real remote. A dump of the first 64 KB and of the
  LittleFS partition of a used remote would be a good further test.
- `game_command` was tested directly. Its console wrapper only compiles.
- A sequence number of `otadata` near 2^32 was not compared.

## Tests on the device

1. Save the NVS partition of a C++ remote. Start Rust, check all settings, boards and Wi-Fi. Go back to C++ and check again. Compare the two
   partitions.
2. The same with an installed game: C++ to Rust to C++, with an install in each.
3. Install and remove games with `scripts/install_game.py` while connected to a board, over ESP-NOW and over Bluetooth. Watch for
   disconnects. This erases many sectors, with interrupts off on both cores.
4. Measure the longest gap between two control packets during that, and compare it with the C++ firmware.
5. Pair a board, and turn the remote off at once. The board must still be there afterwards.
6. Pull the battery while settings are saved, several times.
7. Measure the free stack of `Worker` after a game was installed.
