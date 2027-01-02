var e={source:`docs/hardware-tests.md`,route:`hardware-tests`,title:`Hardware tests`,group:`For developers`,description:`What to try on a real remote before a release.`,html:`<p>A test plan for a new firmware on a real remote. Tests on a computer cannot show whether chips, radio and power
work, and <strong>this firmware controls a vehicle</strong>. So the plan finds the big problems first, with nothing connected
that can move.</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Stage</th>
<th>Vehicle</th>
<th>Finds</th>
</tr>
</thead>
<tbody>
<tr>
<td><a href="#0-before-the-first-flash">0</a></td>
<td>off</td>
<td>Nothing yet. Prepares the comparison and the way back</td>
</tr>
<tr>
<td><a href="#1-first-start-self-test-image">1</a></td>
<td>off</td>
<td>No start, memory errors, broken drivers</td>
</tr>
<tr>
<td><a href="#2-normal-firmware-without-a-vehicle">2</a></td>
<td>off</td>
<td>Lost settings, UI, console, crash reports</td>
</tr>
<tr>
<td><a href="#3-power-and-sleep">3</a></td>
<td>off</td>
<td>Remote stays on, does not wake, charges wrongly</td>
</tr>
<tr>
<td><a href="#4-the-link-on-the-bench">4</a></td>
<td>on, cannot move</td>
<td>Wrong control values, late packets, no failsafe</td>
</tr>
<tr>
<td><a href="#5-wi-fi-updates-and-games">5</a></td>
<td>on, cannot move</td>
<td>Update, Wi-Fi, long flash writes</td>
</tr>
<tr>
<td><a href="#6-long-runs">6</a></td>
<td>on, cannot move</td>
<td>Leaks, rare crashes</td>
</tr>
<tr>
<td><a href="#7-first-ride">7</a></td>
<td>rides</td>
<td>What the bench cannot show</td>
</tr>
</tbody>
</table></div>
<p><strong>&quot;Off&quot;</strong> means: battery of the vehicle disconnected or its switch off. The normal firmware connects to a paired
board by itself.</p>
<p><strong>&quot;Cannot move&quot;</strong> means: the wheel is off the ground and clear of everything, or the motor is disconnected. Someone
can cut the power without reaching past the wheel.</p>
<p>Do the stages in order. <strong>Stop and go back to the old version</strong> if one of these happens from stage 4 on: a restart
while connected, a stick value that is wrong or frozen, or a vehicle that does not notice a lost remote. Write down
the last lines of the log.</p>
<p>In this plan, the <strong>old version</strong> is the release that is on the remote now, and the <strong>new version</strong> is the one to
test. The commands are for Pingumote and version 0.13.0. For another board or version, change the file names: the
version is the text in <code>firmware/VERSION</code>. <a href="#other-boards">Other boards</a> lists what is different there.</p>
<h3 id="what-is-known-so-far">What is known so far</h3>
<p>One Pingumote has run test versions of this firmware, with the bootloader of an older release. Its self-test passed,
and so did deep sleep: power off, start with the button, wake by USB, off with USB connected, and a setting saved
right before power-off. Also a crash with core dump, ten restarts and 60 saves in a row. A real update over Wi-Fi to
the C++ release 0.12.2 took 58 seconds and kept the settings. Eight checks for updates, ten changes between ESP-NOW
and Wi-Fi and four cancelled connections worked too. <strong>The rest from stage 2 on is open for version 0.13.0, above all
the link to a board.</strong> From stage 1, still open are touch and stick movement, and whether vibration, tones and LED are
right. Numbers to compare with:</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Part</th>
<th>Result on that Pingumote</th>
</tr>
</thead>
<tbody>
<tr>
<td>Start</td>
<td><code>Boot complete</code> after 1.50 s, ten restarts in a row. PSRAM at 80 MHz, setting 4, 2 to 6 work, the same each time</td>
</tr>
<tr>
<td>Memory</td>
<td>119 KB of internal RAM free before the radio starts. ESP-NOW and Wi-Fi take 36 KB, Bluetooth 48 KB, with their threads</td>
</tr>
<tr>
<td>Code in PSRAM</td>
<td>3,006 KB equal to the flash</td>
</tr>
<tr>
<td>Display</td>
<td>33.4 ms for a full frame: scene 3.5, drawing 28.1, waiting for the panel 0.5</td>
</tr>
<tr>
<td>Charger</td>
<td>Registers as in 1.4: <code>5c</code>, <code>1a</code>, <code>10</code>, <code>10</code>, <code>62</code>. No fault, 4,224 mV</td>
</tr>
<tr>
<td>Motion sensor</td>
<td>0.982 g</td>
</tr>
<tr>
<td>Radio</td>
<td>ESP-NOW listens on 14 channels. Bluetooth and Wi-Fi find boards and networks</td>
</tr>
<tr>
<td>Restarts</td>
<td>The checks <code>watchdog</code> and <code>crash</code>. The core dump of the first of four crashes in a row is kept</td>
</tr>
</tbody>
</table></div>
<h2 id="0-before-the-first-flash">0. Before the first flash</h2>
<p><code>COMx</code> is the port of the remote. All commands run in the main folder of the repository. Install the
<a href="/docs/development/#tools">tools</a> first.</p>
<ol>
<li>
<p><strong>Recommended, not required: save the whole flash.</strong> It brings back every setting, pairing and game as they are
today. Without it you can still go back, see <a href="#back-to-the-old-version">Back to the old version</a>. The backup
helps if the new version damages the settings.</p>
<pre><code>python -m esptool --chip esp32s3 -p COMx read-flash 0 0x1000000 backup.bin
</code></pre>
<p>Expected: <code>Read 16777216 bytes</code>, and a file of exactly that size. Make it twice and compare the two with <code>fc /b</code>
or <code>cmp</code>. The settings can change between two reads, because the remote starts in between, so differences from
0x9000 to 0xDFFF are fine. <strong>Keep the file private: it contains the Wi-Fi password and the pairing codes.</strong></p>
</li>
<li>
<p><strong>Have the way back ready:</strong> download the <code>.zip</code> of the old version for your board from the
<a href="https://github.com/techfoundrynz/Pubmote/releases" target="_blank" rel="noopener noreferrer">releases</a> and unpack it. If you like, run the commands of
<a href="#back-to-the-old-version">Back to the old version</a> once now, while it is still on the remote.</p>
</li>
<li>
<p><strong>Note how the old version behaves</strong>, to compare later. Open the console and save the log:</p>
<pre><code>python -m serial.tools.miniterm COMx 115200 --dtr 0 --rts 0 | Tee-Object old.log
</code></pre>
<p>This is for PowerShell. In other shells use <code>| tee old.log</code>. <code>Ctrl</code> + <code>]</code> ends it. It also ends when the port
goes away: start it again then, with another file name.</p>
<p>Run <code>version</code>, <code>diagnostics</code>, <code>coredump_info</code> and <code>settings before1</code>. In the web tool, download the settings
backup. Also note:</p>
<ul>
<li>About page: battery voltage, and the battery diagnostics, once with and once without USB</li>
<li>Time from pressing the power button to the first picture</li>
<li>Current from the battery in deep sleep, if you can measure it</li>
<li>Smoothness of menu pages and games. A video helps</li>
</ul>
</li>
<li>
<p>Charge the battery to about 50 %. Stay with the remote during stages 1 to 3 while it charges.</p>
</li>
</ol>
<p>Build both images:</p>
<pre><code>python firmware/tools/build.py --selftest pingumote_esp32s3_touch_amoled_132
python firmware/tools/build.py pingumote_esp32s3_touch_amoled_132
</code></pre>
<p>The results are in <code>firmware/dist</code>. Keep the two <code>.elf</code> files: only they can explain a crash.</p>
<h3 id="back-to-the-old-version">Back to the old version</h3>
<p>The bootloader in the ROM of the chip cannot be erased, so the remote can always be flashed again.</p>
<ul>
<li>
<p><strong>Without a backup.</strong> Take <code>firmware.bin</code> from the <code>.zip</code> of the old version for the board:</p>
<pre><code>python -m esptool --chip esp32s3 -p COMx erase-region 0xE000 0x2000
python -m esptool --chip esp32s3 -p COMx write-flash 0x10000 firmware.bin
</code></pre>
<p>Expected: <code>Hash of data verified.</code>, then the old version starts. Settings, pairings, Wi-Fi details and games stay:
both versions write them in the same formats. The first command matters after an update over the air, because the
remote would otherwise start the other application. The web tool, without &quot;erase&quot;, works in place of the second
command. It also writes bootloader, partition table and the games of the release, so games that you installed
yourself are gone.</p>
</li>
<li>
<p><strong>If the settings are damaged</strong> and you have no backup: write the old version as above, then also run
<code>erase-region 0x9000 0x5000</code>. The remote starts with the defaults. Pair, calibrate and join Wi-Fi again, or
restore the settings backup of the web tool.</p>
</li>
<li>
<p><strong>With a backup</strong>, everything as on the day it was made:</p>
<pre><code>python -m esptool --chip esp32s3 -p COMx write-flash 0 backup.bin
</code></pre>
</li>
<li>
<p><strong>The computer does not see the remote.</strong> In deep sleep the USB port is off: hold the power button for a second,
or unplug and connect USB again, and start the command at that moment. If the firmware crashes too early, connect
GPIO 0 to ground (the BOOT button, if the board has one) while you connect USB. Then the chip waits for <code>esptool</code>.</p>
</li>
</ul>
<h2 id="1-first-start-self-test-image">1. First start: self-test image</h2>
<p>This image never starts the tasks that send control packets. It checks the hardware and prints the result. Only the
application is written, so bootloader, settings and games stay.</p>
<pre><code>python -m esptool --chip esp32s3 -p COMx erase-region 0xE000 0x2000
python -m esptool --chip esp32s3 -p COMx write-flash 0x10000 firmware/dist/pingumote_esp32s3_touch_amoled_132-v0.13.0.selftest.bin
python -m serial.tools.miniterm COMx 115200 --dtr 0 --rts 0 | Tee-Object selftest.log
</code></pre>
<p>The first command makes the bootloader use the first of the two places for an application. The terminal often
connects too late for the first lines: type <code>reboot</code> in it to see a start from the beginning.</p>
<p>Do not open the pages for Wi-Fi, updates and pairing in this image. They wait for tasks that do not run.</p>
<h3 id="11-does-it-start">1.1 Does it start?</h3>
<p>The riskiest moment on a board that has not run it yet: PSRAM, the second core and code in PSRAM.</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Look for</th>
<th>If not</th>
</tr>
</thead>
<tbody>
<tr>
<td><code>rst:0x...</code> and lines of the bootloader</td>
<td>Not flashed right. Write <code>bootloader.bin</code> from the <code>.zip</code> to address 0 and try again</td>
</tr>
<tr>
<td><code>PSRAM 80 MHz, tuned setting .., .. to .. work</code> and <code>SPI SRAM memory test OK</code></td>
<td><code>PSRAM tuning fail</code>, <code>using 40 MHz</code> or <code>failed memory test</code>: the remote may run, but slowly or not for long. Stop here and send the log</td>
</tr>
<tr>
<td><code>Instructions copied and mapped to SPIRAM, ... KB</code>. Note the time in front</td>
<td>Nothing after the bootloader: clocks, PSRAM or the code copy. Go back and send the log</td>
</tr>
<tr>
<td>No <code>Guru Meditation</code>, <code>panicked at</code>, <code>task_wdt</code> or repeated <code>rst:</code></td>
<td>Copy everything from the panic line to <code>Rebooting...</code>. <code>coredump_info</code> after the next start tells if a dump was saved</td>
</tr>
<tr>
<td>Splash screen with correct colours, then the menu</td>
<td>Log says <code>Boot complete</code> but the screen is dark: panel driver. Go on with the console</td>
</tr>
<tr>
<td><code>Boot complete</code></td>
<td>The last line before shows the step that hangs. After 5 s the watchdog restarts the remote</td>
</tr>
</tbody>
</table></div>
<p>Repeat ten times: unplug, power off with the button, power on. PSRAM timing depends on the temperature, so also try
once with a cool and once with a warm remote, and run <code>selftest psram</code> each time.</p>
<h3 id="12-automatic-checks">1.2 Automatic checks</h3>
<p><strong>Results only count after a power-on and after a deep sleep.</strong> The clocks of the ADC, the pads and the power control
of the chip keep their settings through a restart, a crash and flashing. So a driver can work only because the old
version set something that the new one forgot, and then fail when the battery was empty once. The self-test does most
of this by itself, 5 s after the splash screen, when the computer is connected:</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Start</th>
<th>What happens</th>
</tr>
</thead>
<tbody>
<tr>
<td>1</td>
<td><code>restarting once to clear the RTC domain</code>: a reset that also clears those settings. Left out after a power-on</td>
</tr>
<tr>
<td>2</td>
<td>13 checks that need nobody. The last one, <code>wake</code>, sleeps for 3 s</td>
</tr>
<tr>
<td>3</td>
<td><code>boot</code> says <code>woke from deep sleep with the timer</code>. Then all checks run. If one failed in start 2, <code>boot</code> fails too</td>
</tr>
</tbody>
</table></div>
<p>The port can close at each start: open the terminal again at once, and write into another file. If the screen stays
dark after <code>wake</code>, hold the button for a second. After a crash nothing restarts, so that you see the reason. The last
line then says that the results do not count: type <code>reboot</code>.</p>
<p><strong>The self-test cannot clear everything:</strong> the analog parts of the chip, the charger, the other chips on I2C, the panel
and the PSRAM keep their state as long as they have power. So also do this once: disconnect USB and the battery, wait
a minute, connect both, and let the self-test run. Without it, the results of the board do not count.</p>
<p>In start 3, stand ready: three checks ask you to touch the screen, move the stick and press the button. To run all
again, type <code>selftest</code>. <code>selftest imu</code> runs one, <code>selftest results</code> shows the last results, <code>selftest list</code> shows all.</p>
<p>Each check ends with one line, <code>selftest &lt;number&gt; &lt;name&gt; PASS|FAIL|SKIP &lt;time&gt; ms &lt;text&gt;</code>. The last line must be
<code>selftest DONE 21 checks, 0 failed</code>.</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Check</th>
<th>What you do</th>
<th>Good result on Pingumote</th>
</tr>
</thead>
<tbody>
<tr>
<td><code>boot</code></td>
<td></td>
<td><code>reset PowerOn</code> or the reason of the last start, right version and board</td>
</tr>
<tr>
<td><code>memory</code></td>
<td></td>
<td><code>small blocks of core 0 in PSRAM: 0</code>. Note all numbers. Also note &quot;atomics in PSRAM work&quot;: either answer is fine, the firmware does not rely on it</td>
</tr>
<tr>
<td><code>psram</code></td>
<td></td>
<td><code>octal, 80 MHz, tuned setting ..</code>, several MB written and read, and <code>.. KB of code in PSRAM are right</code>. <strong>Write down the setting and the row of settings that work.</strong> It takes some seconds</td>
</tr>
<tr>
<td><code>clock</code></td>
<td></td>
<td>A pause of 200 ms takes 200,000 to 205,000 us</td>
</tr>
<tr>
<td><code>partitions</code></td>
<td></td>
<td>16384 KB, six partitions, <code>runs app0, next start app0, next update into app1</code></td>
</tr>
<tr>
<td><code>storage</code></td>
<td></td>
<td>PASS. It uses its own namespace and removes its values</td>
</tr>
<tr>
<td><code>files</code></td>
<td></td>
<td>Finds the games. Nothing is written</td>
</tr>
<tr>
<td><code>display</code></td>
<td></td>
<td>Note the times. Sending 466 x 466 pixels alone takes about 11,000 us</td>
</tr>
<tr>
<td><code>touch</code></td>
<td>Touch the coloured screen, then with two fingers. Look for wrong colours, lines and a shifted edge</td>
<td><code>touched at X .. Y ..</code> fits the place</td>
</tr>
<tr>
<td><code>stick</code></td>
<td>Move it to both ends for 5 s</td>
<td>The raw value moves by more than half of 0 to 4095, <code>result</code> goes from about -1 to +1 in the right direction, and back to exactly <code>+0.000</code></td>
</tr>
<tr>
<td><code>button</code></td>
<td>Press shortly, below a second. If the remote has more buttons, it asks for each</td>
<td><code>pressed for ... ms</code></td>
</tr>
<tr>
<td><code>imu</code></td>
<td>Lay it down</td>
<td>0.95 to 1.05 g, and turn rates near 0</td>
</tr>
<tr>
<td><code>charger</code></td>
<td></td>
<td><code>battery ... mV</code> as on the About page of the old version, <code>USB power true</code>, fault <code>0x0</code>. FAIL with <code>STOP, disconnect USB</code> means that a register of <a href="#14-charger-before-you-leave-it-alone">1.4</a> is wrong or cannot be read</td>
</tr>
<tr>
<td><code>haptic</code>, <code>buzzer</code>, <code>led</code></td>
<td>Feel, hear, look</td>
<td>Vibration, two tones, red then green then blue on all four LEDs. PASS alone only means that the commands went out. <code>led</code> says SKIP if the LED is off in the settings</td>
</tr>
<tr>
<td><code>sampler</code></td>
<td></td>
<td>PASS</td>
</tr>
<tr>
<td><code>espnow</code></td>
<td></td>
<td>PASS. &quot;Nothing heard&quot; is normal when no board is near</td>
</tr>
<tr>
<td><code>ble</code></td>
<td></td>
<td>PASS. A board that is switched on shows as heard, but nothing connects to it</td>
</tr>
<tr>
<td><code>wifi</code></td>
<td></td>
<td>Finds your networks. Shows only the number and the signal strength</td>
</tr>
<tr>
<td><code>stacks</code></td>
<td></td>
<td>At least 1,024 bytes of each stack were never used. Runs last, so that the radio has run before. Note all numbers</td>
</tr>
</tbody>
</table></div>
<p>If one check fails, the others still count. Run a failed one again alone, twice.</p>
<h3 id="13-checks-that-restart-the-remote">1.3 Checks that restart the remote</h3>
<p>After each, the remote starts again, and the check <code>boot</code> tells whether it came back for the right reason.</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Type</th>
<th>Do</th>
<th>Then <code>boot</code> must say</th>
</tr>
</thead>
<tbody>
<tr>
<td><code>selftest watchdog</code></td>
<td>Wait 5 s</td>
<td><code>the task watchdog restarted the remote</code></td>
</tr>
<tr>
<td><code>selftest crash</code></td>
<td></td>
<td><code>core dump of system with .. addresses</code></td>
</tr>
<tr>
<td><code>selftest wake</code></td>
<td></td>
<td><code>woke from deep sleep with the timer</code></td>
</tr>
<tr>
<td><code>selftest sleep</code></td>
<td>Leave USB connected. When the screen is dark, wait ten seconds and hold the button for a second. Then open the console again</td>
<td><code>woke from deep sleep with the button</code></td>
</tr>
</tbody>
</table></div>
<p>After the crash check, also run <code>coredump_print</code> and then <code>coredump_erase</code>. The web tool can decode the backtrace
with the <code>.elf</code> file of the self-test image.</p>
<h3 id="14-charger-before-you-leave-it-alone">1.4 Charger, before you leave it alone</h3>
<p>A wrong register of the SY6970 could charge the battery too fast or too high.</p>
<ol>
<li>
<p>Run <code>selftest charger</code> with USB connected. It prints all registers from 0x00 on, and fails if one of these does
not have the right value:</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Register</th>
<th>Must be</th>
<th>Meaning</th>
</tr>
</thead>
<tbody>
<tr>
<td>0x00, 1st value</td>
<td><code>1c</code> or <code>5c</code></td>
<td>At most 1500 mA from USB, input on</td>
</tr>
<tr>
<td>0x03, 4th value</td>
<td>bit 4 set, bit 5 clear: the first digit is 1, 5, 9 or d</td>
<td>Charging on, 5 V output off</td>
</tr>
<tr>
<td>0x04, 5th value</td>
<td><code>10</code> or <code>90</code></td>
<td>1024 mA into the battery</td>
</tr>
<tr>
<td>0x05, 6th value</td>
<td><code>10</code></td>
<td>Stops below 64 mA</td>
</tr>
<tr>
<td>0x06, 7th value</td>
<td><code>60</code> or <code>62</code></td>
<td>Charges up to 4224 mV</td>
</tr>
</tbody>
</table></div>
<p><strong>If 0x04 or 0x06 is higher, disconnect USB</strong> and go back to the old version.</p>
</li>
<li>
<p>Watch the first full charge. The remote must not get hotter than with the old version, and the battery must stop
at about 4.2 V.</p>
</li>
</ol>
<h2 id="2-normal-firmware-without-a-vehicle">2. Normal firmware, without a vehicle</h2>
<pre><code>python -m esptool --chip esp32s3 -p COMx write-flash 0x10000 firmware/dist/pingumote_esp32s3_touch_amoled_132-v0.13.0.dev.bin
</code></pre>
<ol>
<li><strong>Settings survive.</strong> All pages show the values from before: brightness, units, colours, sounds, paired boards,
Wi-Fi name, stick calibration, pins. Compare <code>settings after1</code> with <code>settings before1</code> from stage 0: only the
<code>id</code> differs.</li>
<li><strong>They survive the way back too.</strong> Change three settings, install the old version without erasing, and check them
there. Then flash the new version again and check once more.</li>
<li><strong>Restart.</strong> Type <code>reboot</code>. The reset line shows <code>rst:0x3</code>. Watch whether the port stays open on the computer. If
it closes, the web tool reports a disconnected device: write that down.</li>
<li><strong>Web tool.</strong> Connect with the browser: device information, download diagnostics, read and save settings, save
and restore a backup, change an input pin and change it back.</li>
<li><strong>Console.</strong> Paste a long line, press Tab, use <code>help</code>. Pull the cable while <code>help</code> prints, connect again: the
prompt comes back.</li>
<li><strong>Rotation.</strong> Pick 90°, 180°, 270° and none on the Display page. The page turns at once. Each
time: tap buttons near the edges, swipe between two pages, and look for old parts of the picture. On the
waveshare the pages are wide at 90° and 270°.</li>
<li><strong>Screens.</strong> Open every page. Look for torn pictures while a page slides, wrong fonts, and text outside the round
screen. Compare with the old version. Then swipe between Menu and Settings for a minute.</li>
<li><strong>Inputs.</strong> Navigate with the stick, the button, a double press and a long press. Calibrate the stick once.</li>
<li><strong>Motion.</strong> Double tap, raise to wake, lower to dim. Try <code>Pocket mode</code>.</li>
<li><strong>Sound, light, vibration.</strong> All sounds of the Sound page, all LED modes, all vibration patterns. LED and
tone at the same time while Wi-Fi is on: no flicker.
Tap, scroll and hold on the screen, and go through a list with the stick: a click, nothing, a soft buzz, and a
light tick that feels clearly weaker than the click. If it does not, compare effects 26, 25 and 24 in
<code>drv2605.rs</code>. Turn <strong>UI haptics</strong> off: only the riding alerts still vibrate, and the connection alerts.</li>
<li><strong>Crash report.</strong> Type <code>crash</code>. The remote prints a backtrace and restarts, and the splash screen shows a
notice. <code>coredump_info</code> prints <code>coredump: found</code>. Read it with the web tool and with <code>esp-coredump</code>, see <a href="/docs/development/#core-dump">core
dump</a>.</li>
<li><strong>Memory.</strong> <code>diagnostics</code> with the menu open, after ten minutes, and after each big action. <code>internal_min</code>
should stay above 1,000. <code>psram_free</code> must not go down each time you open and close the same page.</li>
</ol>
<h2 id="3-power-and-sleep">3. Power and sleep</h2>
<p>USB off, unless the step says otherwise. The vehicle is still off.</p>
<ol>
<li>Turn the remote off. <strong>It must stay dark</strong> for a minute. Then a short tap: stays dark. Then hold for 0.6 s: it
starts.</li>
<li>Compare the time from the press to the first picture with the old version.</li>
<li>Off, connect USB: it starts and shows the charge screen. Pull USB without a tap: it turns off again.</li>
<li><strong>Off with USB connected:</strong> stays dark. Pull USB for five seconds, connect again: the charge screen comes. The
wake must not be read as a button press.</li>
<li>A short tap while it is off and charges: stays dark.</li>
<li>Go through the twelve points in <a href="/docs/charging/">charging</a>, &quot;Plug in while on Stats or Menu&quot; and following.</li>
<li>Auto off: set the shortest time and wait. Move the stick in between once: the time starts again.</li>
<li>Hold the power button for a second with a menu, a game and the Wi-Fi page open: it turns off each time.</li>
<li>Turn it off directly after you changed a setting. After the start the change is there.</li>
<li>Pull the battery, or use a bench supply, while settings are saved, five times. Settings are the old or the new
ones, never the defaults.</li>
<li>Shipping mode from Extras: cancel once, then confirm. The remote only starts with USB. Try to enter it with USB
connected: it refuses.</li>
<li>Lower the supply voltage slowly until it resets. The next start reports a brownout.</li>
<li><strong>Empty battery, boards without the SY6970</strong> (avaspark, leafblaster, waveshare). Use a bench supply in place of
the battery. 2.9 V for one second: it beeps and stays on. 2.9 V for ten seconds: it beeps, vibrates and turns
off after 5 to 8 s. At 3.7 V the button starts it, and a setting changed just before is still there.</li>
<li>Leave it off overnight. Battery voltage, or the current, as with the old version. A higher current means that a
memory or the second core stays on.</li>
</ol>
<h2 id="4-the-link-on-the-bench">4. The link, on the bench</h2>
<p><strong>The vehicle cannot move.</strong> See the top of this page. In VESC Tool, open the page that shows the remote's input
(for Refloat: AppUI), so that you see what the board receives.</p>
<p>First for the transport that you use (ESP-NOW or Bluetooth), then for the other.</p>
<ol>
<li>
<p><strong>Connect.</strong> Start the board first, then the remote; then the other way round. It connects as fast as with the
old version. The signal bars look right.</p>
</li>
<li>
<p><strong>Stick.</strong> Centre is 0. Forward raises the value, back lowers it, full travel reaches the same ends as with the
old version. It returns to exactly 0. Move it slowly and look for jumps and steps.</p>
</li>
<li>
<p><strong>Button.</strong> One press is one press on the board. Hold and double press as set.</p>
</li>
<li>
<p><strong>Menu.</strong> Open the menu while you hold the stick forward: the board gets 0. Close it with the stick still held:
it stays 0 until the stick was in the centre once.</p>
</li>
<li>
<p><strong>Lost remote.</strong> This is the most important test. Hold the stick at half and then, one after the other:</p>
<ul>
<li>turn the remote off with the button</li>
<li>type <code>crash</code></li>
<li>type <code>reboot</code></li>
<li>carry the remote out of range, or put it into a closed metal box</li>
</ul>
<p>The board must go to its safe state as fast as with the old version. Then the remote connects again by itself,
with value 0.</p>
</li>
<li>
<p><strong>Lost board.</strong> Switch the board off. The remote shows it, vibrates, and connects again when the board is back.
The log line <code>Link stale: no data for ...</code> has the same time as with the old version.
With <strong>Connection alerts</strong> on, disconnect in the menu: without looking, you can tell the three
sounds and vibrations apart. Turn the remote off while connected: no alert. At the edge of the range it does not
rattle.</p>
</li>
<li>
<p><strong>Charging.</strong> Connect USB while the stats page controls the board: the page stays, and control goes on.</p>
</li>
<li>
<p><strong>Telemetry.</strong> Speed, battery, temperature and distance as in VESC Tool, while the wheel turns slowly.</p>
</li>
<li>
<p><strong>Pairing.</strong> Delete the board, turn the remote off, start, and pair again. Turn the remote off right after: the
board is still there after the start.</p>
</li>
<li>
<p><strong>Two boards</strong>, if you have them: change between them.
A board with Float Accessories 4.0.0 is refused at once with &quot;Update Required&quot;.</p>
</li>
<li>
<p><strong>New pins</strong> from the web tool while you hold the stick: the value goes to 0 and works again after the change.</p>
</li>
<li>
<p><strong>Lock</strong>, with Float Accessories 4.7.0 and Refloat: lock the board in the menu, and the page <strong>Board locked</strong> comes
up. Move the board: three clicks for a short move, and the red page with sound and vibration for the alarm, also
during a game. Stop the alarm, unlock with a finger and with the button, and turn the board off during the alarm. Turn
the remote on after an alarm: the page says so. In a pocket, nothing unlocks the board.</p>
</li>
</ol>
<h3 id="gaps-between-packets">Gaps between packets</h3>
<p>A flash write stops both cores and also the interrupts of the radio. Compare both versions on the same bench:</p>
<ol>
<li>On the board, print the longest time between two packets of the remote every ten seconds (a small Lisp or Lua
script, or a second ESP32 that listens). Expected without disturbance: about 20 ms.</li>
<li>Save settings again and again for ten minutes, from the settings page and from the web tool.</li>
<li>Install and remove a game ten times while connected: <code>python scripts/install_game.py --port COMx fs/games/flappy.lua</code>, then <code>python scripts/install_game.py --port COMx --remove flappy</code>.</li>
</ol>
<p>A gap up to about 50 ms is a normal erase. A gap that reaches the time limit of the board, or a lost connection that
the old version does not have, is a reason to stop.</p>
<h3 id="cold-and-warm-radio">Cold and warm radio</h3>
<p>The radio corrects its frequency and power once a second while the temperature changes. Nobody has measured this with
the Rust firmware yet. For ESP-NOW and then for Bluetooth:</p>
<ol>
<li>Put the remote into a refrigerator for half an hour, in a closed bag against wet parts. Do not go below 0 °C.</li>
<li>Turn it on and connect at once, with the board a few metres away. Note the signal bars and the longest gap between
two packets, as above.</li>
<li>Leave it on without a break, with the brightest screen, until it is warm: an hour, best in the sun or near a heater.
Do not go above 45 °C.</li>
<li>Signal and gaps must be as good as at the start, and as with the old version. A link that gets worse while the
remote gets warm, and is good again after <code>reboot</code>, means that the correction does not work.</li>
</ol>
<h2 id="5-wi-fi-updates-and-games">5. Wi-Fi, updates and games</h2>
<ol>
<li>Scan, join a WPA2 network, an open one, and one that allows only WPA3. <strong>The last one may fail:</strong> the radio
library does not support WPA3.</li>
<li>Wrong password: a clear message, and the next try works.</li>
<li>Leave the Wi-Fi page during a scan and during a join. The board connects again each time.</li>
<li>Update check, then a download. Leave the page once in the middle. The log shows <code>Updater stack minimum free: ... bytes</code>: at least 10,000.</li>
<li><strong>From the old version to the new one over the air</strong>, as every user will do it. It needs the new version as a
release or prerelease on GitHub, and a remote with the old version that has settings, two paired boards and a
game of your own.
<ul>
<li>Note <code>settings before2</code> on the old version. Update from the Update page. The bootloader prints
<code>Loaded app from partition at offset 0x700000</code> (or <code>0x10000</code>, if the remote had an update before).</li>
<li><code>settings after2</code>: only the <code>id</code> differs. Boards, stick calibration, Wi-Fi and the game are there. The remote
connects to the board.</li>
<li>Go <a href="#back-to-the-old-version">back to the old version</a> over USB, with both commands, and check again. The
Update page only offers newer versions.</li>
</ul>
</li>
<li>During the download, the UI stays usable, and <code>diagnostics</code> shows enough internal memory.</li>
<li>Play each game for five minutes: speed, sound, vibration, high score. Start and leave each game ten times, then
compare <code>diagnostics</code>.</li>
</ol>
<h2 id="6-long-runs">6. Long runs</h2>
<p>The vehicle cannot move.</p>
<ol>
<li>Two hours connected with the stats page open and the stick moved now and then. No restart, no lost connection,
<code>internal_min</code> steady.</li>
<li>One hour with Bluetooth, 30 times board off and on.</li>
<li>50 times: off, on, connected.</li>
<li>One hour of menus and games while charging.</li>
</ol>
<h3 id="stacks">Stacks</h3>
<p>The build adds up the stack of each thread, but cannot see calls through pointers. An update once needed 23 KB more
than it said. So type <code>stacks</code> after each of these, without a restart in between. <strong>Each stack needs 2,000 bytes that
were never used:</strong></p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>What to do first</th>
<th>Watch</th>
</tr>
</thead>
<tbody>
<tr>
<td>Bluetooth: pair, use it on the bench for ten minutes, lose the board and find it again, change to ESP-NOW and back</td>
<td><code>bluetooth</code>, <code>control</code></td>
</tr>
<tr>
<td>Open every page and every dialog once, with a warning on the stats page. Turn the screen in the settings</td>
<td><code>ui</code></td>
</tr>
<tr>
<td>Install, start and leave each game. Whack decodes pictures, which needs the most</td>
<td><code>ui</code>, <code>worker</code></td>
</tr>
<tr>
<td>Join a WPA2 network with a new password, look for updates, cancel a download</td>
<td><code>system</code>, <code>worker</code></td>
</tr>
<tr>
<td>A whole update: the log line <code>Updater stack minimum free</code></td>
<td>at least 10,000</td>
</tr>
</tbody>
</table></div>
<p>The threads of the radio library are not in the list. Their sizes are those that the library asks for.</p>
<p>After each run: <code>diagnostics</code>, <code>stacks</code>, <code>coredump_info</code>. Any core dump is a finding, also if you did not notice a restart.</p>
<h2 id="7-first-ride">7. First ride</h2>
<p>Only if stages 1 to 6 had no open question about control, link or restarts.</p>
<ol>
<li>Repeat 4.2 and 4.5 with the remote exactly as it will be used.</li>
<li>Walk next to the vehicle, or ride at walking speed, in an empty place, with protection. Have a way to stop that
does not need the remote.</li>
<li>Ten minutes slowly. Then look at <code>diagnostics</code> and <code>coredump_info</code> before you go faster.</li>
<li>Do not change settings, install games or charge while you ride, until the gaps from stage 4 are known to be harmless.</li>
</ol>
<h2 id="other-boards">Other boards</h2>
<p>All stages again, with the name of the board in the file names. Different from Pingumote:</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Board</th>
<th>Pay attention to</th>
</tr>
</thead>
<tbody>
<tr>
<td><code>avaspark_esp32s3_touch_128</code></td>
<td>Quad PSRAM and code in flash, so slower and without the line &quot;Instructions copied&quot;. GC9A01 display on SPI at 80 MHz: chip select, backlight brightness together with tones. Its console is on UART0, so on the port of the board's USB serial chip. Battery voltage from the ADC, about 4650 mV with USB. <code>imu</code> and <code>haptic</code> say SKIP</td>
</tr>
<tr>
<td><code>leafblaster_..._co5300</code>, <code>leafblaster_..._sh8601</code></td>
<td>Take the image that fits the display. The other shows a dark or shifted picture. Battery voltage from the ADC. No charger chip, haptic or LED, so the checks <code>haptic</code> and <code>led</code> say SKIP</td>
</tr>
<tr>
<td><code>waveshare_esp32s3_touch_amoled_206</code></td>
<td>AXP2101 charger. The check <code>charger</code> does not read its registers, so watch the first full charge as in 1.4, step 2. 410 x 502 pixels. <code>stick</code>, <code>haptic</code>, <code>buzzer</code> and <code>led</code> say SKIP. The power button is on GPIO 0, the pin that selects the download mode: do not hold it while you connect USB</td>
</tr>
</tbody>
</table></div>
<ul>
<li>Remotes with an active-high button wake in another way (EXT0 for the charger). Do stage 3 completely.</li>
<li>Remotes with a horizontal stick axis: check both axes in 1.2 and 4.2.</li>
</ul>
<h2 id="what-to-send-back">What to send back</h2>
<ul>
<li>The log files, from the first line of the bootloader on. <strong>Look through them first:</strong> they can contain network
names and addresses. Logs of versions up to 0.12.1 can also contain the Wi-Fi password.</li>
<li><code>selftest results</code> and the output of <code>memory</code>, <code>display</code> and <code>charger</code>.</li>
<li>For a crash: the text from the panic to the restart, <code>coredump_print</code>, and which <code>.elf</code> file belongs to it.</li>
</ul>
`,headings:[{id:`what-is-known-so-far`,title:`What is known so far`,level:3},{id:`0-before-the-first-flash`,title:`0. Before the first flash`,level:2},{id:`back-to-the-old-version`,title:`Back to the old version`,level:3},{id:`1-first-start-self-test-image`,title:`1. First start: self-test image`,level:2},{id:`11-does-it-start`,title:`1.1 Does it start?`,level:3},{id:`12-automatic-checks`,title:`1.2 Automatic checks`,level:3},{id:`13-checks-that-restart-the-remote`,title:`1.3 Checks that restart the remote`,level:3},{id:`14-charger-before-you-leave-it-alone`,title:`1.4 Charger, before you leave it alone`,level:3},{id:`2-normal-firmware-without-a-vehicle`,title:`2. Normal firmware, without a vehicle`,level:2},{id:`3-power-and-sleep`,title:`3. Power and sleep`,level:2},{id:`4-the-link-on-the-bench`,title:`4. The link, on the bench`,level:2},{id:`gaps-between-packets`,title:`Gaps between packets`,level:3},{id:`cold-and-warm-radio`,title:`Cold and warm radio`,level:3},{id:`5-wi-fi-updates-and-games`,title:`5. Wi-Fi, updates and games`,level:2},{id:`6-long-runs`,title:`6. Long runs`,level:2},{id:`stacks`,title:`Stacks`,level:3},{id:`7-first-ride`,title:`7. First ride`,level:2},{id:`other-boards`,title:`Other boards`,level:2},{id:`what-to-send-back`,title:`What to send back`,level:2}]};export{e as default};