# Hardware tests

A test plan for a new firmware on a real remote. Tests on a computer cannot show whether chips, radio and power
work, and **this firmware controls a vehicle**. So the plan finds the big problems first, with nothing connected
that can move.

| Stage | Vehicle | Finds |
| --- | --- | --- |
| [0](#0-before-the-first-flash) | off | Nothing yet. Prepares the comparison and the way back |
| [1](#1-first-start-self-test-image) | off | No start, memory errors, broken drivers |
| [2](#2-normal-firmware-without-a-vehicle) | off | Lost settings, UI, console, crash reports |
| [3](#3-power-and-sleep) | off | Remote stays on, does not wake, charges wrongly |
| [4](#4-the-link-on-the-bench) | on, cannot move | Wrong control values, late packets, no failsafe |
| [5](#5-wi-fi-updates-games-and-pets) | on, cannot move | Update, Wi-Fi, long flash writes |
| [6](#6-long-runs) | on, cannot move | Leaks, rare crashes |
| [7](#7-first-ride) | rides | What the bench cannot show |

**"Off"** means: battery of the vehicle disconnected or its switch off. The normal firmware connects to a paired
board by itself.

**"Cannot move"** means: the wheel is off the ground and clear of everything, or the motor is disconnected. Someone
can cut the power without reaching past the wheel.

Do the stages in order. **Stop and go back to the old version** if one of these happens from stage 4 on: a restart
while connected, a stick value that is wrong or frozen, or a vehicle that does not notice a lost remote. Write down
the last lines of the log.

In this plan, the **old version** is the release that is on the remote now, and the **new version** is the one to
test. The commands are for Pingumote and version 0.13.0. For another board or version, change the file names: the
version is the text in `firmware/VERSION`. [Other boards](#other-boards) lists what is different there.

### What is known so far

One Pingumote has run test versions of this firmware, with the bootloader of an older release. Its self-test passed,
and so did deep sleep: power off, start with the button, wake by USB, off with USB connected, and a setting saved
right before power-off. Also a crash with core dump, ten restarts and 60 saves in a row. A real update over Wi-Fi to
the C++ release 0.12.2 took 58 seconds and kept the settings. Eight checks for updates, ten changes between ESP-NOW
and Wi-Fi and four cancelled connections worked too. **The rest from stage 2 on is open for version 0.13.0, above all
the link to a board.** From stage 1, still open are touch and stick movement, and whether vibration, tones and LED are
right. Numbers to compare with:

| Part | Result on that Pingumote |
| --- | --- |
| Start | `Boot complete` after 1.50 s, ten restarts in a row. PSRAM at 80 MHz, setting 4, 2 to 6 work, the same each time |
| Memory | 119 KB of internal RAM free before the radio starts. ESP-NOW and Wi-Fi take 36 KB, Bluetooth 48 KB, with their threads |
| Code in PSRAM | 3,006 KB equal to the flash |
| Display | 33.4 ms for a full frame: scene 3.5, drawing 28.1, waiting for the panel 0.5 |
| Charger | Registers as in 1.4: `5c`, `1a`, `10`, `10`, `62`. No fault, 4,224 mV |
| Motion sensor | 0.982 g |
| Radio | ESP-NOW listens on 14 channels. Bluetooth and Wi-Fi find boards and networks |
| Restarts | The checks `watchdog` and `crash`. The core dump of the first of four crashes in a row is kept |

## 0. Before the first flash

`COMx` is the port of the remote. All commands run in the main folder of the repository. Install the
[tools](development.md#tools) first.

1. **Recommended, not required: save the whole flash.** It brings back every setting, pairing and game as they are
   today. Without it you can still go back, see [Back to the old version](#back-to-the-old-version). The backup
   helps if the new version damages the settings.

       python -m esptool --chip esp32s3 -p COMx read-flash 0 0x1000000 backup.bin

   Expected: `Read 16777216 bytes`, and a file of exactly that size. Make it twice and compare the two with `fc /b`
   or `cmp`. The settings can change between two reads, because the remote starts in between, so differences from
   0x9000 to 0xDFFF are fine. **Keep the file private: it contains the Wi-Fi password and the pairing codes.**
2. **Have the way back ready:** download the `.zip` of the old version for your board from the
   [releases](https://github.com/techfoundrynz/Pubmote/releases) and unpack it. If you like, run the commands of
   [Back to the old version](#back-to-the-old-version) once now, while it is still on the remote.
3. **Note how the old version behaves**, to compare later. Open the console and save the log:

       python -m serial.tools.miniterm COMx 115200 --dtr 0 --rts 0 | Tee-Object old.log

   This is for PowerShell. In other shells use `| tee old.log`. `Ctrl` + `]` ends it. It also ends when the port
   goes away: start it again then, with another file name.

   Run `version`, `diagnostics`, `coredump_info` and `settings before1`. In the web tool, download the settings
   backup. Also note:
   - About page: battery voltage, and the battery diagnostics, once with and once without USB
   - Time from pressing the power button to the first picture
   - Current from the battery in deep sleep, if you can measure it
   - Smoothness of menu pages and games. A video helps
4. Charge the battery to about 50 %. Stay with the remote during stages 1 to 3 while it charges.

Build both images:

    python firmware/tools/build.py --selftest pingumote_esp32s3_touch_amoled_132
    python firmware/tools/build.py pingumote_esp32s3_touch_amoled_132

The results are in `firmware/dist`. Keep the two `.elf` files: only they can explain a crash.

### Back to the old version

The bootloader in the ROM of the chip cannot be erased, so the remote can always be flashed again.

- **Without a backup.** Take `firmware.bin` from the `.zip` of the old version for the board:

      python -m esptool --chip esp32s3 -p COMx erase-region 0xE000 0x2000
      python -m esptool --chip esp32s3 -p COMx write-flash 0x10000 firmware.bin

  Expected: `Hash of data verified.`, then the old version starts. Settings, pairings, Wi-Fi details and games stay:
  both versions write them in the same formats. The first command matters after an update over the air, because the
  remote would otherwise start the other application. The web tool, without "erase", works in place of the second
  command. It also writes bootloader, partition table and the games of the release, so games that you installed
  yourself are gone.
- **If the settings are damaged** and you have no backup: write the old version as above, then also run
  `erase-region 0x9000 0x5000`. The remote starts with the defaults. Pair, calibrate and join Wi-Fi again, or
  restore the settings backup of the web tool.
- **With a backup**, everything as on the day it was made:

      python -m esptool --chip esp32s3 -p COMx write-flash 0 backup.bin
- **The computer does not see the remote.** In deep sleep the USB port is off: hold the power button for a second,
  or unplug and connect USB again, and start the command at that moment. If the firmware crashes too early, connect
  GPIO 0 to ground (the BOOT button, if the board has one) while you connect USB. Then the chip waits for `esptool`.

## 1. First start: self-test image

This image never starts the tasks that send control packets. It checks the hardware and prints the result. Only the
application is written, so bootloader, settings and games stay.

    python -m esptool --chip esp32s3 -p COMx erase-region 0xE000 0x2000
    python -m esptool --chip esp32s3 -p COMx write-flash 0x10000 firmware/dist/pingumote_esp32s3_touch_amoled_132-v0.13.0.selftest.bin
    python -m serial.tools.miniterm COMx 115200 --dtr 0 --rts 0 | Tee-Object selftest.log

The first command makes the bootloader use the first of the two places for an application. The terminal often
connects too late for the first lines: type `reboot` in it to see a start from the beginning.

Do not open the pages for Wi-Fi, updates and pairing in this image. They wait for tasks that do not run.

### 1.1 Does it start?

The riskiest moment on a board that has not run it yet: PSRAM, the second core and code in PSRAM.

| Look for | If not |
| --- | --- |
| `rst:0x...` and lines of the bootloader | Not flashed right. Write `bootloader.bin` from the `.zip` to address 0 and try again |
| `PSRAM 80 MHz, tuned setting .., .. to .. work` and `SPI SRAM memory test OK` | `PSRAM tuning fail`, `using 40 MHz` or `failed memory test`: the remote may run, but slowly or not for long. Stop here and send the log |
| `Instructions copied and mapped to SPIRAM, ... KB`. Note the time in front | Nothing after the bootloader: clocks, PSRAM or the code copy. Go back and send the log |
| No `Guru Meditation`, `panicked at`, `task_wdt` or repeated `rst:` | Copy everything from the panic line to `Rebooting...`. `coredump_info` after the next start tells if a dump was saved |
| Splash screen with correct colours, then the menu | Log says `Boot complete` but the screen is dark: panel driver. Go on with the console |
| `Boot complete` | The last line before shows the step that hangs. After 5 s the watchdog restarts the remote |

Repeat ten times: unplug, power off with the button, power on. PSRAM timing depends on the temperature, so also try
once with a cool and once with a warm remote, and run `selftest psram` each time.

### 1.2 Automatic checks

**Results only count after a power-on and after a deep sleep.** The clocks of the ADC, the pads and the power control
of the chip keep their settings through a restart, a crash and flashing. So a driver can work only because the old
version set something that the new one forgot, and then fail when the battery was empty once. The self-test does most
of this by itself, 5 s after the splash screen, when the computer is connected:

| Start | What happens |
| --- | --- |
| 1 | `restarting once to clear the RTC domain`: a reset that also clears those settings. Left out after a power-on |
| 2 | 13 checks that need nobody. The last one, `wake`, sleeps for 3 s |
| 3 | `boot` says `woke from deep sleep with the timer`. Then all checks run. If one failed in start 2, `boot` fails too |

The port can close at each start: open the terminal again at once, and write into another file. If the screen stays
dark after `wake`, hold the button for a second. After a crash nothing restarts, so that you see the reason. The last
line then says that the results do not count: type `reboot`.

**The self-test cannot clear everything:** the analog parts of the chip, the charger, the other chips on I2C, the panel
and the PSRAM keep their state as long as they have power. So also do this once: disconnect USB and the battery, wait
a minute, connect both, and let the self-test run. Without it, the results of the board do not count.

In start 3, stand ready: three checks ask you to touch the screen, move the stick and press the button. To run all
again, type `selftest`. `selftest imu` runs one, `selftest results` shows the last results, `selftest list` shows all.

Each check ends with one line, `selftest <number> <name> PASS|FAIL|SKIP <time> ms <text>`. The last line must be
`selftest DONE 21 checks, 0 failed`.

| Check | What you do | Good result on Pingumote |
| --- | --- | --- |
| `boot` | | `reset PowerOn` or the reason of the last start, right version and board |
| `memory` | | `small blocks of core 0 in PSRAM: 0`. Note all numbers. Also note "atomics in PSRAM work": either answer is fine, the firmware does not rely on it |
| `psram` | | `octal, 80 MHz, tuned setting ..`, several MB written and read, and `.. KB of code in PSRAM are right`. **Write down the setting and the row of settings that work.** It takes some seconds |
| `clock` | | A pause of 200 ms takes 200,000 to 205,000 us |
| `partitions` | | 16384 KB, six partitions, `runs app0, next start app0, next update into app1` |
| `storage` | | PASS. It uses its own namespace and removes its values |
| `files` | | Finds the games. Nothing is written |
| `display` | | Note the times. Sending 466 x 466 pixels alone takes about 11,000 us |
| `touch` | Touch the coloured screen, then with two fingers. Look for wrong colours, lines and a shifted edge | `touched at X .. Y ..` fits the place |
| `stick` | Move it to both ends for 5 s | The raw value moves by more than half of 0 to 4095, `result` goes from about -1 to +1 in the right direction, and back to exactly `+0.000` |
| `button` | Press shortly, below a second | `pressed for ... ms` |
| `imu` | Lay it down | 0.95 to 1.05 g, and turn rates near 0 |
| `charger` | | `battery ... mV` as on the About page of the old version, `USB power true`, fault `0x0`. FAIL with `STOP, disconnect USB` means that a register of [1.4](#14-charger-before-you-leave-it-alone) is wrong or cannot be read |
| `haptic`, `buzzer`, `led` | Feel, hear, look | Vibration, two tones, red then green then blue on all four LEDs. PASS alone only means that the commands went out. `led` says SKIP if the LED is off in the settings |
| `sampler` | | PASS |
| `espnow` | | PASS. "Nothing heard" is normal when no board is near |
| `ble` | | PASS. A board that is switched on shows as heard, but nothing connects to it |
| `wifi` | | Finds your networks. Shows only the number and the signal strength |
| `stacks` | | At least 1,024 bytes of each stack were never used. Runs last, so that the radio has run before. Note all numbers |

If one check fails, the others still count. Run a failed one again alone, twice.

### 1.3 Checks that restart the remote

After each, the remote starts again, and the check `boot` tells whether it came back for the right reason.

| Type | Do | Then `boot` must say |
| --- | --- | --- |
| `selftest watchdog` | Wait 5 s | `the task watchdog restarted the remote` |
| `selftest crash` | | `core dump of system with .. addresses` |
| `selftest wake` | | `woke from deep sleep with the timer` |
| `selftest sleep` | Leave USB connected. When the screen is dark, wait ten seconds and hold the button for a second. Then open the console again | `woke from deep sleep with the button` |

After the crash check, also run `coredump_print` and then `coredump_erase`. The web tool can decode the backtrace
with the `.elf` file of the self-test image.

### 1.4 Charger, before you leave it alone

A wrong register of the SY6970 could charge the battery too fast or too high.

1. Run `selftest charger` with USB connected. It prints all registers from 0x00 on, and fails if one of these does
   not have the right value:

   | Register | Must be | Meaning |
   | --- | --- | --- |
   | 0x00, 1st value | `1c` or `5c` | At most 1500 mA from USB, input on |
   | 0x03, 4th value | bit 4 set, bit 5 clear: the first digit is 1, 5, 9 or d | Charging on, 5 V output off |
   | 0x04, 5th value | `10` or `90` | 1024 mA into the battery |
   | 0x05, 6th value | `10` | Stops below 64 mA |
   | 0x06, 7th value | `60` or `62` | Charges up to 4224 mV |

   **If 0x04 or 0x06 is higher, disconnect USB** and go back to the old version.
2. Watch the first full charge. The remote must not get hotter than with the old version, and the battery must stop
   at about 4.2 V.

## 2. Normal firmware, without a vehicle

    python -m esptool --chip esp32s3 -p COMx write-flash 0x10000 firmware/dist/pingumote_esp32s3_touch_amoled_132-v0.13.0.dev.bin

1. **Settings survive.** All pages show the values from before: brightness, units, colours, sounds, paired boards,
   Wi-Fi name, stick calibration, pins. Compare `settings after1` with `settings before1` from stage 0: only the
   `id` differs.
2. **They survive the way back too.** Change three settings, install the old version without erasing, and check them
   there. Then flash the new version again and check once more.
3. **Restart.** Type `reboot`. The reset line shows `rst:0x3`. Watch whether the port stays open on the computer. If
   it closes, the web tool reports a disconnected device: write that down.
4. **Web tool.** Connect with the browser: device information, download diagnostics, read and save settings, save
   and restore a backup, change an input pin and change it back.
5. **Console.** Paste a long line, press Tab, use `help`. Pull the cable while `help` prints, connect again: the
   prompt comes back.
6. **Rotation.** Pick 90°, 180°, 270° and none on the settings page. The page turns at once, before you save. Each
   time: tap buttons near the edges, swipe between two pages, and look for old parts of the picture. On the
   waveshare the pages are wide at 90° and 270°.
7. **Screens.** Open every page. Look for torn pictures while a page slides, wrong fonts, and text outside the round
   screen. Compare with the old version. Then swipe between Menu and Settings for a minute.
8. **Inputs.** Navigate with the stick, the button, a double press and a long press. Calibrate the stick once.
9. **Motion.** Double tap, raise to wake, lower to dim. Try `Pocket mode`.
10. **Sound, light, vibration.** All sounds of the settings page, all LED modes, all vibration patterns. LED and
    tone at the same time while Wi-Fi is on: no flicker.
11. **Crash report.** Type `crash`. The remote prints a backtrace and restarts, and the splash screen shows a
    notice. `coredump_info` prints `coredump: found`. Read it with the web tool and with `esp-coredump`, see [core
    dump](development.md#core-dump).
12. **Memory.** `diagnostics` with the menu open, after ten minutes, and after each big action. `internal_min`
    should stay above 1,000. `psram_free` must not go down each time you open and close the same page.

## 3. Power and sleep

USB off, unless the step says otherwise. The vehicle is still off.

1. Turn the remote off. **It must stay dark** for a minute. Then a short tap: stays dark. Then hold for 0.6 s: it
   starts.
2. Compare the time from the press to the first picture with the old version.
3. Off, connect USB: it starts and shows the charge screen. Pull USB without a tap: it turns off again.
4. **Off with USB connected:** stays dark. Pull USB for five seconds, connect again: the charge screen comes. The
   wake must not be read as a button press.
5. A short tap while it is off and charges: stays dark.
6. Go through the twelve points in [charging](charging.md), "Plug in while on Stats or Menu" and following.
7. Auto off: set the shortest time and wait. Move the stick in between once: the time starts again.
8. Hold the power button for a second with a menu, a game and the Wi-Fi page open: it turns off each time.
9. Turn it off directly after you changed a setting. After the start the change is there.
10. Pull the battery, or use a bench supply, while settings are saved, five times. Settings are the old or the new
    ones, never the defaults.
11. Shipping mode from Extras: cancel once, then confirm. The remote only starts with USB. Try to enter it with USB
    connected: it refuses.
12. Lower the supply voltage slowly until it resets. The next start reports a brownout.
13. **Empty battery, boards without the SY6970** (avaspark, leafblaster, waveshare). Use a bench supply in place of
    the battery. 2.9 V for one second: it beeps and stays on. 2.9 V for ten seconds: it beeps, vibrates and turns
    off after 5 to 8 s. At 3.7 V the button starts it, and a setting changed just before is still there.
14. Leave it off overnight. Battery voltage, or the current, as with the old version. A higher current means that a
    memory or the second core stays on.

## 4. The link, on the bench

**The vehicle cannot move.** See the top of this page. In VESC Tool, open the page that shows the remote's input
(for Refloat: AppUI), so that you see what the board receives.

First for the transport that you use (ESP-NOW or Bluetooth), then for the other.

1. **Connect.** Start the board first, then the remote; then the other way round. It connects as fast as with the
   old version. The signal bars look right.
2. **Stick.** Centre is 0. Forward raises the value, back lowers it, full travel reaches the same ends as with the
   old version. It returns to exactly 0. Move it slowly and look for jumps and steps.
3. **Button.** One press is one press on the board. Hold and double press as set.
4. **Menu.** Open the menu while you hold the stick forward: the board gets 0. Close it with the stick still held:
   it stays 0 until the stick was in the centre once.
5. **Lost remote.** This is the most important test. Hold the stick at half and then, one after the other:
   - turn the remote off with the button
   - type `crash`
   - type `reboot`
   - carry the remote out of range, or put it into a closed metal box

   The board must go to its safe state as fast as with the old version. Then the remote connects again by itself,
   with value 0.
6. **Lost board.** Switch the board off. The remote shows it, vibrates, and connects again when the board is back.
   The log line `Link stale: no data for ...` has the same time as with the old version.
7. **Charging.** Connect USB while the stats page controls the board: the page stays, and control goes on.
8. **Telemetry.** Speed, battery, temperature and distance as in VESC Tool, while the wheel turns slowly.
9. **Pairing.** Delete the board, turn the remote off, start, and pair again. Turn the remote off right after: the
   board is still there after the start.
10. **Two boards**, if you have them: change between them.
    A board with Float Accessories 4.0.0 is refused at once with "Update Required".
11. **New pins** from the web tool while you hold the stick: the value goes to 0 and works again after the change.

### Gaps between packets

A flash write stops both cores and also the interrupts of the radio. Compare both versions on the same bench:

1. On the board, print the longest time between two packets of the remote every ten seconds (a small Lisp or Lua
   script, or a second ESP32 that listens). Expected without disturbance: about 20 ms.
2. Save settings again and again for ten minutes, from the settings page and from the web tool.
3. Install and remove a game ten times while connected: `python scripts/install_game.py --port COMx
   fs/games/flappy.lua`, then `python scripts/install_game.py --port COMx --remove flappy`.

A gap up to about 50 ms is a normal erase. A gap that reaches the time limit of the board, or a lost connection that
the old version does not have, is a reason to stop.

### Cold and warm radio

The radio corrects its frequency and power once a second while the temperature changes. Nobody has measured this with
the Rust firmware yet. For ESP-NOW and then for Bluetooth:

1. Put the remote into a refrigerator for half an hour, in a closed bag against wet parts. Do not go below 0 °C.
2. Turn it on and connect at once, with the board a few metres away. Note the signal bars and the longest gap between
   two packets, as above.
3. Leave it on without a break, with the brightest screen, until it is warm: an hour, best in the sun or near a heater.
   Do not go above 45 °C.
4. Signal and gaps must be as good as at the start, and as with the old version. A link that gets worse while the
   remote gets warm, and is good again after `reboot`, means that the correction does not work.

## 5. Wi-Fi, updates, games and pets

1. Scan, join a WPA2 network, an open one, and one that allows only WPA3. **The last one may fail:** the radio
   library does not support WPA3.
2. Wrong password: a clear message, and the next try works.
3. Leave the Wi-Fi page during a scan and during a join. The board connects again each time.
4. Update check, then a download. Leave the page once in the middle. The log shows `Updater stack minimum free: ...
   bytes`: at least 10,000.
5. **From the old version to the new one over the air**, as every user will do it. It needs the new version as a
   release or prerelease on GitHub, and a remote with the old version that has settings, two paired boards and a
   game of your own.
   - Note `settings before2` on the old version. Update from the Update page. The bootloader prints
     `Loaded app from partition at offset 0x700000` (or `0x10000`, if the remote had an update before).
   - `settings after2`: only the `id` differs. Boards, stick calibration, Wi-Fi and the game are there. The remote
     connects to the board.
   - Go [back to the old version](#back-to-the-old-version) over USB, with both commands, and check again. The
     Update page only offers newer versions.
6. During the download, the UI stays usable, and `diagnostics` shows enough internal memory.
7. Play each game for five minutes: speed, sound, vibration, high score. Start and leave each game ten times, then
   compare `diagnostics`.
8. [Pets](pets.md), with ESP-NOW and with Bluetooth:
   - Browse, turn ten pages slowly and ten fast, tap through the animations. Search for a word, and for one without a
     pet. Leave during a download. The board connects again each time.
   - Apply a pet, then another one, and restart: the second one is there. Turn the power off during Apply: the old one
     or the new one is there, and nothing restarts by itself.
   - Main screen with `--perf-log`, without a pet and with one, standing and moving: note `render` and `dirty`. The
     numbers and dials must move as smoothly as without it.
   - It does what the [tables](pets.md#what-it-does) say: connect, turn the wheel slowly in both directions, tap it, turn
     the board off, charge. With a warning the text is there at once, and the pet goes away.
   - Stop for three seconds: the pet has the screen. Turn the wheel: the speed is there at once. Turn the board off while
     the wheel turns: the speed stays until the board answers or the remote gives up.
   - From the menu to the main screen, standing and with a turning wheel: only the pet or only the speed is there from
     the start. Hold the remote up: the pet keeps its pace.
   - Tap the values and swipe down over the pet: they work as without it. In pocket mode it stands still.
   - Hide and show the pet while the board is connected: `diagnostics` shows no longer gaps than before.
   - `diagnostics` before, with a pet on the main screen, in the gallery and afterwards. Internal memory stays the same.

## 6. Long runs

The vehicle cannot move.

1. Two hours connected with the stats page open and the stick moved now and then. No restart, no lost connection,
   `internal_min` steady.
2. One hour with Bluetooth, 30 times board off and on.
3. 50 times: off, on, connected.
4. One hour of menus and games while charging.

### Stacks

The build adds up the stack of each thread, but cannot see calls through pointers. An update once needed 23 KB more
than it said. So type `stacks` after each of these, without a restart in between. **Each stack needs 2,000 bytes that
were never used:**

| What to do first | Watch |
| --- | --- |
| Bluetooth: pair, use it on the bench for ten minutes, lose the board and find it again, change to ESP-NOW and back | `bluetooth`, `control` |
| Open every page and every dialog once, with a warning on the stats page. Turn the screen in the settings | `ui` |
| Install, start and leave each game. Whack decodes pictures, which needs the most | `ui`, `worker` |
| Join a WPA2 network with a new password, look for updates, cancel a download | `system`, `worker` |
| A whole update: the log line `Updater stack minimum free` | at least 10,000 |

The threads of the radio library are not in the list. Their sizes are those that the library asks for.

After each run: `diagnostics`, `stacks`, `coredump_info`. Any core dump is a finding, also if you did not notice a restart.

## 7. First ride

Only if stages 1 to 6 had no open question about control, link or restarts.

1. Repeat 4.2 and 4.5 with the remote exactly as it will be used.
2. Walk next to the vehicle, or ride at walking speed, in an empty place, with protection. Have a way to stop that
   does not need the remote.
3. Ten minutes slowly. Then look at `diagnostics` and `coredump_info` before you go faster.
4. Do not change settings, install games or charge while you ride, until the gaps from stage 4 are known to be harmless.

## Other boards

All stages again, with the name of the board in the file names. Different from Pingumote:

| Board | Pay attention to |
| --- | --- |
| `avaspark_esp32s3_touch_128` | Quad PSRAM and code in flash, so slower and without the line "Instructions copied". GC9A01 display on SPI at 80 MHz: chip select, backlight brightness together with tones. Its console is on UART0, so on the port of the board's USB serial chip. Battery voltage from the ADC, about 4650 mV with USB. `imu` and `haptic` say SKIP |
| `leafblaster_..._co5300`, `leafblaster_..._sh8601` | Take the image that fits the display. The other shows a dark or shifted picture. Battery voltage from the ADC. No charger chip, haptic or LED, so the checks `haptic` and `led` say SKIP |
| `waveshare_esp32s3_touch_amoled_206` | AXP2101 charger. The check `charger` does not read its registers, so watch the first full charge as in 1.4, step 2. 410 x 502 pixels. `stick`, `haptic`, `buzzer` and `led` say SKIP. The power button is on GPIO 0, the pin that selects the download mode: do not hold it while you connect USB |

- Remotes with an active-high button wake in another way (EXT0 for the charger). Do stage 3 completely.
- Remotes with a horizontal stick axis: check both axes in 1.2 and 4.2.

## What to send back

- The log files, from the first line of the bootloader on. **Look through them first:** they can contain network
  names and addresses. Logs of versions up to 0.12.1 can also contain the Wi-Fi password.
- `selftest results` and the output of `memory`, `display` and `charger`.
- For a crash: the text from the panic to the restart, `coredump_print`, and which `.elf` file belongs to it.
