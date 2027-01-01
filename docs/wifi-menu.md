# Wi-Fi menu and keyboard

**Menu > Settings > Wi-Fi** finds networks and saves one of them. [Updates over the air](ota.md) and the web tool use
the same saved network.

- **Scan networks** lists the networks nearby, the strongest first. Tap one to connect. A network without a password
  connects at once.
- **Other network** is for a hidden one: type its name, then its password.
- The saved network is at the top. Tap it to connect again, or choose **Forget saved network**.

A network is saved once the remote is connected. Networks that only allow WPA3 do not work. Those that also allow
WPA2 do.

If a connection fails, a dialog tells you. When the password did not work, **Edit password** opens the keyboard with
what you typed.

## Wi-Fi and the board

The remote has one radio. **Scanning or connecting ends the link to your board.** Opening the page and typing do not.

- **Back** stops Wi-Fi and starts the link to the board again (Bluetooth or ESP-NOW). It connects if it was
  connected or connecting before. If you had disconnected the board, it stays so.
- If that fails, the page stays open. Press Back again to retry.
- The Update page works in the same way. If no network is saved, its button **Set up Wi-Fi** opens this menu, and
  Back leads to the update again.
- While the radio changes over, a page with an animation blocks all input, for at least half a second.

## Keyboard

- Tap a key several times to go through its letters. After a pause of one second, the next tap types a new letter.
- **abc / ABC** changes between small and capital letters.
- The key at the bottom left changes between letters, digits and symbols: **123**, **#+=**, **abc**.
- Hold **Del** to delete more.
- **Done** accepts. The arrow at the top goes back without a change.
- A password shows as stars until you press **Show**.
- It also works with the stick, see [Joystick navigation](joystick-navigation.md).

A name has up to 32 bytes. A password has 8 to 63 bytes, or 64 hexadecimal digits, or is empty for an open network.
The keyboard only types ASCII. Other letters that are already in the text stay, and can be deleted.

## In the code

| Part | File in `firmware` |
| --- | --- |
| Page | `slint/ui/wifi.slint`, `crates/screens/src/screens/wifi_screen.rs` |
| Keyboard, not tied to Wi-Fi | `slint/ui/keyboard.slint`, `crates/core/src/keypad.rs` |
| Handing over the radio | `crates/services/src/radio_session.rs` |
| Wi-Fi | `crates/net/src/wifi.rs`, `crates/hal/src/esp/wifi_sta.rs` |

Tests: `crates/screens/tests/network_screens.rs`, `crates/core/tests/keypad.rs`,
`crates/services/tests/radio_session_test.rs` and `crates/net/tests/wifi.rs`. The [simulator](simulator.md) has
networks to try it with.
