# Known issues

What the firmware does wrong or cannot do today. Paths start at `firmware/crates`.

If you fix one, remove it here. For everything between the stick and the board, add a test that shows the new behaviour.

## Worth knowing

| Issue | Where | Effect |
| --- | --- | --- |
| **A Bluetooth board that offers no way to write looks connected** | `control/src/comms_ble.rs`, `setup` | Telemetry works, but the board never gets the stick. Only a board with a damaged Bluetooth service does that |
| **No WPA3-only and no "Enhanced Open" Wi-Fi** | Espressif's Wi-Fi libraries | Only updates need Wi-Fi. [Why, and the ways out](design-choices.md#wi-fi-and-updates) |
| **No way back by itself after a bad update** | the [bootloader](design-choices.md#bootloader) | If a new version cannot start, only USB helps |
| **A plain charger does not count as power on boards without a charger chip** | `services/src/powermanagement.rs` | With an empty battery these remotes turn off although they charge. Charging goes on while they are off. A computer on the USB port counts, but not on the avaspark, whose console is not on USB |
| **Going back to firmware 0.12 right after a power loss can lose boards or calibration** | `hal/src/nvs_flash` | Only if the power failed during a save, and the old firmware starts before this one has started once. Then the old firmware deletes the record. This firmware repairs it |
| **Slint and `rustls` keep some counters in PSRAM** | their crates | The atomic instruction of the ESP32-S3 does not work there. No fault was seen, but nobody knows what it can do. Our own code [avoids it](design-choices.md#memory) |

## Radio

| Issue | Where | Effect |
| --- | --- | --- |
| A Bluetooth link that ends within its first two round trips is not always tried again | `control/src/comms_ble.rs`, `connect` | The remote shows "connecting" until it gives up after 30 s. Connect again by hand |
| If the user changes the board while a Bluetooth link starts, the link to the old board is accepted | `control/src/comms_ble.rs`, `on_connected` | The gap is short |
| A Bluetooth connection right after a disconnection can wait 2 s | `control/src/comms_ble.rs`, `on_connect_failed` | A delay |
| After a failed change between ESP-NOW and Bluetooth, the new link stays selected | `control/src/comms.rs`, `comms_select_driver` | The next try does not change back first |
| With a remote connected over Bluetooth, the Float Accessories page can change between "Connected" and "Connecting" | firmware of the VESC Express | The control of the board is not affected. The VESC Express sends its answers to the link that spoke last, which is mostly the remote. [vesc_express#142](https://github.com/vedderb/vesc_express/pull/142) solves it |
| Over Bluetooth, the stick reaches a VESC Express unevenly while its Wi-Fi access point is on | firmware of the VESC Express | Both share one radio, so in every 101 ms there are 30 to 40 ms without Bluetooth packets. A changing stick arrives 20 ms later on average and 60 ms at worst, but nothing is lost. Without Wi-Fi the pauses are gone |
| A radio keeps 21 KB (Wi-Fi, ESP-NOW) or 29 KB (Bluetooth) of internal RAM after its first use | `hal/src/esp/heap.rs`, `RADIO_BLOCKS` | Until the next restart. The other radio uses most of it again |

## Charger, sound, vibration, sensors

| Issue | Where | Effect |
| --- | --- | --- |
| The battery reads 4844 mV when the SY6970 does not answer | `drivers/src/sy6970.rs`, `power_state` | 100 %, not "unknown" |
| The start of the SY6970 turns its 5 V output on for a moment | `drivers/src/sy6970.rs`, `configure` | The next write turns it off. It was taken over from the library XPowersLib |
| A failed cut-off of an empty battery is not reported | `services/src/charge/charge_driver.rs`, `enter_protection_mode` | The remote stays on and tries again at each round |
| Touch controllers stay awake in deep sleep, and so does the GC9A01 panel | `drivers/src/touch.rs`, `drivers/src/panel.rs` | Costs some battery, not measured |
| Tones below 77 Hz fail while another PWM output runs, such as the button light of the Pingumote | `hal/src/ledc_clock.rs` | The tone before is played. Only a game can ask for such tones |
| Single tones and melodies each remember only their own last frequency | `core/src/buzzer.rs` | After a change between the two, the first tone can have the wrong pitch |
| A failed calibration of the vibration chip counts as success | `drivers/src/drv2605.rs`, `init` | No vibration, and the only sign is `Calibration failed` in the log |
| A failed reading of the motion sensor looks like a tap | `drivers/src/qmi8658.rs`, `get_data` | An error can count as a double tap, which starts the auto-off time again |

## Screens and console

| Issue | Where | Effect |
| --- | --- | --- |
| A pairing code above 2,147,483,647 shows as a negative number | `screens/src/ui/pairing_feedback.rs` | The number can differ from the one that the board shows |
| The message about a receiver that is too old shows only 8 bits of its version | `control/src/receiver.rs` | Version 257 would show as 1. The check itself is right |
| "8–63 password bytes" shows a gap | `screens/src/screens/wifi_screen.rs`, `editor_done` | The font has no long dash |
| The motion page has no name for a double tap | `screens/src/screens/imu_calibration_screen.rs` | It shows "Unknown" |
| The console on USB always uses the simple mode | `services/src/console.rs`, `probe` | No history and no completion. The answer of a smart terminal ends up in front of the first command, and the start waits 500 ms |
| More than 1 KB sent to the USB console without waiting for answers can arrive damaged | `hal/src/esp/console.rs` | What does not fit into the buffer waits in the hardware, where a request of the PC for the name of the device overwrites 10 bytes. `install_game.py` waits for each answer |
| The console drops letters that are not ASCII | `core/src/line_editor.rs`, `finish` | A Wi-Fi name such as `Café`, saved with the web tool, loses the `é`. Choose the network on the remote instead |
| "Waiting for button release before sleep..." comes every 10 ms | `services/src/powermanagement.rs`, `enter_sleep_internal` | Fills the log while the button is held |
| A panic text names the source file with its path on the build computer | the compiler | `trim-paths` of Cargo would remove it, but is not stable yet |

## Tools

- **`mklittlefs` cannot read a games partition any more after a remote wrote to it.** It only knows version 2.0 of
  the format, the remote writes 2.1. The other direction works, so the package can be made with it.
- **`esp-coredump` shows no names of threads**, because it looks for those of FreeRTOS.
