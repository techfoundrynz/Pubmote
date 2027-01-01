# Charging and power

What the remote does with USB power and its battery. The boards differ:

| Board | Charger chip | Sees USB power | Starts when USB is connected | Shows charging current | Shipping mode |
| --- | --- | --- | --- | --- | --- |
| Pingumote | SY6970 | yes | yes | yes | yes |
| Waveshare 2.06 | AXP2101 | yes | no | no | no |
| Avaspark, Leafblaster | none | no | no | no | no |

A star (*) marks what needs a board that sees USB power.

- [Charge page](#charge-page)
- [LED](#led)
- [Time left](#time-left)
- [On, off and wake](#on-off-and-wake)
- [Empty battery](#empty-battery)
- [Extras and shipping mode](#extras-and-shipping-mode)
- [If it does not charge](#if-it-does-not-charge)
- [Checks on a remote](#checks-on-a-remote)
- [In the code](#in-the-code)

## Charge page

Only on boards that see USB power. It shows the battery in percent and **Charging**, **Charged** or **Power
connected**, and the charging current if the chip measures it. The Pingumote also says **Battery not detected**.

**It opens** once each time you connect USB.

- Not while the stats page is linked to a board, or tries to be. Leaving that page would take away the control of
  the board. The charge page comes when you disconnect or open the menu.
- Not over settings, calibration, games, pairing, Wi-Fi, updates or a dialog. It comes when you are back on the
  stats page or the menu.
- Not if USB was already connected at a normal start. Only if the charger started the remote.

**It closes** with a tap, and does not come back until you connect USB again. It also closes when you unplug.

**The display goes dark after 30 seconds**, to save the panel. The first tap only turns it on again, for another 30
seconds. On remotes with a motion sensor, moving the remote does the same: a change of 0.2 g for about 50 ms. Lying
still or a single knock does not. Your brightness setting does not change.

## LED

While the page is open, also when it is dark:

| LED | Meaning |
| --- | --- |
| Amber, slowly up and down | Charging |
| Green | Full |
| Weak amber | USB power, but not charging |

If the LED is off in the settings, it stays off.

## Time left

The page can show **About ... min remaining**, in steps of five minutes. The remote learns this from complete
charges, so it shows nothing at first. You do not enter a battery size.

- It needs a chip that measures the charging current, so today only the Pingumote shows it.
- It compares voltage and current with earlier charges, 15 seconds after the start of a charge.
- It learns when the charger says "full", also with the page closed. A charge that was interrupted or had a fault
  does not count.
- Newer charges count more. If the times are very different, for example with a new battery, it starts from zero.
- **Factory reset** clears what it has learned.

It is an estimate from the past, not a promise.

## On, off and wake

| Action | Effect |
| --- | --- |
| Hold the button for 0.5 s | On. A shorter press does nothing, and the display stays dark |
| Hold the button for 1 s | Off, but never while the board is running |
| Hold the button for 10 s | Off, also if a part of the firmware hangs. While the board is running, only after 1 s without telemetry |
| Connect USB while it is off * | On, with the charge page |
| Unplug before you tap the charge page * | Off again, if USB had started it. After a tap it stays on |
| Turn off with USB connected * | Off. The end of a charge or a fault does not start it. Unplug and connect USB to start it |

If button and charger come together, the button counts.

The 0.5 s are measured by the low-power coprocessor (ULP) from the first moment on, while the main processor still
starts. So you can let go before the display shows something. After a press that was too short, the remote sleeps
again before it touches charger, haptic motor or display. Without a clear result, it stays off.

## Empty battery

Below 3.0 V without USB power, the remote beeps. With the SY6970, it then cuts the battery off, and USB starts it
again. The other boards turn off after 5 seconds of low voltage. **While the board is running, they only beep**, and
turn off after the ride. See [Design choices](design-choices.md#power).

## Extras and shipping mode

Tap the version on the About page five times to open **Extras**: factory reset, shipping mode, a test for display
and touch, and the games.

**Shipping mode** (Pingumote) cuts the battery off, for storage or a parcel. Unplug USB first. The remote saves its
settings and turns off. USB starts it again. If USB is connected meanwhile or the charger chip does not answer, the
remote starts again and shows a message.

## If it does not charge

Look **before** you unplug or restart, because that can clear the cause.

1. Open **Menu > About**, swipe to the last page and scroll to the battery. Note voltage, state and current.
2. With the SY6970, the last part has more:

   | Row | Meaning |
   | --- | --- |
   | USB power | The chip sees a good supply |
   | Source | What it takes the supply for |
   | Charge enabled, Mode | Whether it may charge. `Normal` is right |
   | Input limit, Input regulation | How much current it may take, and whether a weak supply or cable holds it back |
   | Fault now, Last fault | The last fault since the start |
   | Sample age | How old the values are |
   | Temperature | Of the sensor on the board. The battery can be cooler |

3. Connect a computer and run `diagnostics` in the [console](development.md#log-and-console). When power is there
   but charging does not start, the firmware writes the registers of the chip to the log by itself.

With the SY6970, the page also says why it charges slowly or not at all:

| Text | Meaning |
| --- | --- |
| **Charging slowly**, Remote is warm | Above about 50 °C, it charges with 512 mA and not with 1024 mA, until it is below 47 °C |
| **Charging paused**, Remote is warm | Above about 60 °C |
| **Charging paused**, Remote is cold | Below about 0 °C |
| **Battery not detected** | The plug of the battery is loose, or its own protection has cut it off |

While the chip charges, it shows about 4.2 V even without a battery. So when no current flows for 5 seconds, charging
stops for 1.5 seconds, and the voltage shows whether there is one. Without one, it tries to charge every 30 seconds.

## Checks on a remote

For a Pingumote, after a change of this part:

1. Plug in while on Stats or Menu: the charge page appears, and the percentage changes.
2. Tap: the page before returns. The remote goes on charging, and the charge page does not come back.
3. Unplug and plug in: it appears again.
4. Turn off on battery, then plug in: it starts without the button and shows the splash screen, then the charge page.
5. Turn off while plugged in: it stays off. Unplug: the display stays off. Plug in: it starts.
6. Holding the button still starts it.
7. Plug in while the stats page controls a board: the page stays, and control goes on. Disconnect or open the menu:
   the charge page appears. If you unplug before that, it does not.
8. Start it by plugging in, do not tap, unplug: it turns off. Do it again with a tap first: it stays on. Start it
   with the button while it charges, unplug: it stays on.
9. Flash or reset it with USB connected: no charge page. Unplug and plug in: it appears.
10. With high and with low brightness: the page has this brightness, and is dark after 30 seconds. One tap: on for
    another 30 seconds. Unplug or tap again: display and LED are as before. Also unplug while it is dark.
11. LED as in the table above, also while the display is dark. With the LED off in the settings, it stays off.
12. Leave it still for 30 seconds: dark. Pick it up: on, and dark again after 30 seconds. If USB had started it,
    unplugging still turns it off.

Shipping mode: unplug USB, open it and cancel: the remote stays on. Confirm: it is off. USB starts it, and the
settings are still there. Connect USB while the dialog is open: it must refuse. The current in storage has not been
measured.

## In the code

| Part | File in `firmware/crates` |
| --- | --- |
| When the page opens, darkens and turns the remote off | `core/src/charge_screen_state.rs` |
| Page | `screens/src/screens/charge_screen.rs`, `firmware/slint/ui/charge.slint` |
| Battery, off, sleep and wake | `services/src/powermanagement.rs` |
| Why the remote woke, empty battery | `core/src/wake.rs`, `core/src/battery.rs` |
| Hold of the button, measured by the ULP | `services/src/wake_button_sampler.rs`, `hal/src/esp/ulp.rs` |
| Charger chips | `drivers/src/sy6970.rs`, `drivers/src/axp2101.rs`, `services/src/charge` |
| Time left | `core/src/charge_estimator.rs`, `services/src/charge/charge_time.rs` |

For new boards:

- **The interrupt of the charger wakes the remote** only if it is an RTC pin (GPIO 0 to 21), is given as `interrupt`
  in `[power]`, and is high when the remote goes to sleep. The remote waits for that.
- **Button and charger share one wake source** (EXT1), which has one active level. The charger is active low. With
  an active-high button the charger uses the other source (EXT0). That keeps a part of the chip powered, so sleep
  takes more current.
- The firmware remembers during sleep whether USB was connected. **Only a change from "no" to "yes" starts the remote.**

Data:
[SY6970 datasheet](https://github.com/Xinyuan-LilyGO/LilyGo-AMOLED-Series/blob/master/datasheet/SY6970%20Datasheet.pdf),
[sleep modes of the ESP32-S3](https://docs.espressif.com/projects/esp-idf/en/stable/esp32s3/api-reference/system/sleep_modes.html).
