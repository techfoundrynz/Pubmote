const e={source:"docs/adding-a-board.md",route:"adding-a-board",title:"Adding a board",group:"For developers",description:"Make the firmware run on other hardware.",html:`<p>A board is one file: <code>firmware/boards/&lt;board&gt;.toml</code>. There is no other list. The build, the tests, the simulator, the
workflows and the release all read that folder. You only write code if the board has a chip that no other board has.</p>
<ol>
<li><a href="#1-check-the-hardware">Check the hardware</a></li>
<li><a href="#2-write-the-board-file">Write the board file</a></li>
<li><a href="#3-test-on-the-computer">Test on the computer</a></li>
<li><a href="#4-test-on-the-remote">Test on the remote</a></li>
<li><a href="#5-release-it">Release it</a></li>
<li><a href="#6-add-a-driver-for-a-new-chip">Add a driver for a new chip</a> (only if needed)</li>
</ol>
<p><a href="/docs/development/">Development</a> says which tools you need and how to flash and read the log.</p>
<h2 id="1-check-the-hardware">1. Check the hardware</h2>
<p>The board must have:</p>
<ul>
<li>An <strong>ESP32-S3 with 16 MB of flash</strong>. The partition table is made for this size.</li>
<li><strong>PSRAM: 8 MB (octal) is recommended.</strong> 2 MB (quad) works too, but pages change more slowly, because the program then runs
from the flash.</li>
<li>A <strong>power button on GPIO 0 to 21</strong>. Only these pins can wake the chip from deep sleep.</li>
<li><strong>A stick on GPIO 1 to 20.</strong> Pins 1 to 10 are the better choice (ADC1).</li>
<li>A <strong>battery that the firmware can measure</strong>: a supported charger chip, or a voltage divider on GPIO 1 to 10 that keeps
the pin below 3.1 V.</li>
<li>A panel from this table. All other chips are optional.</li>
</ul>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Part</th>
<th>Supported chips</th>
<th>Bus</th>
<th>Driver</th>
</tr>
</thead>
<tbody>
<tr>
<td>Panel</td>
<td>GC9A01 (LCD)</td>
<td>SPI</td>
<td><code>firmware/crates/drivers/src/gc9a01.rs</code></td>
</tr>
<tr>
<td>Panel</td>
<td>SH8601, CO5300 (AMOLED)</td>
<td>QSPI</td>
<td><code>firmware/crates/drivers/src/sh8601.rs</code></td>
</tr>
<tr>
<td>Touch</td>
<td>CST816S</td>
<td>I2C 0x15</td>
<td><code>firmware/crates/drivers/src/cst816s.rs</code></td>
</tr>
<tr>
<td>Touch</td>
<td>FT3168 (and FT5x06)</td>
<td>I2C 0x38</td>
<td><code>firmware/crates/drivers/src/ft5x06.rs</code></td>
</tr>
<tr>
<td>Touch</td>
<td>CST9217</td>
<td>I2C 0x5A</td>
<td><code>firmware/crates/drivers/src/cst9217.rs</code></td>
</tr>
<tr>
<td>Charger</td>
<td>SY6970</td>
<td>I2C 0x6A</td>
<td><code>firmware/crates/drivers/src/sy6970.rs</code></td>
</tr>
<tr>
<td>Charger</td>
<td>AXP2101</td>
<td>I2C 0x34</td>
<td><code>firmware/crates/drivers/src/axp2101.rs</code></td>
</tr>
<tr>
<td>Battery without charger chip</td>
<td>voltage divider</td>
<td>ADC</td>
<td><code>firmware/crates/services/src/charge/adc.rs</code></td>
</tr>
<tr>
<td>Motion sensor</td>
<td>QMI8658</td>
<td>I2C 0x6A or 0x6B</td>
<td><code>firmware/crates/drivers/src/qmi8658.rs</code></td>
</tr>
<tr>
<td>Vibration</td>
<td>DRV2605</td>
<td>I2C 0x5A</td>
<td><code>firmware/crates/drivers/src/drv2605.rs</code></td>
</tr>
<tr>
<td>Sound</td>
<td>passive buzzer</td>
<td>PWM</td>
<td><code>firmware/crates/services/src/buzzer.rs</code></td>
</tr>
<tr>
<td>Light</td>
<td>WS2812 LEDs</td>
<td>one pin</td>
<td><code>firmware/crates/services/src/led.rs</code></td>
</tr>
</tbody>
</table></div>
<p>All I2C chips share one bus, so two chips with the same address do not work together. The build checks that.</p>
<p>These pins are never free: 22 to 25 (they do not exist), 26 to 32 (flash), 33 to 37 with octal PSRAM, 19 and 20 with a USB
console, 43 and 44 with a UART console. The build checks that too.</p>
<h2 id="2-write-the-board-file">2. Write the board file</h2>
<p>If the hardware already has a file in <code>firmware/boards/base</code>, such as the CowESP, <a href="#extend-a-base">extend it</a>. Otherwise copy
the file of the most similar board and change it. The name of the file is the name of the board. Use
<code>&lt;maker or name&gt;_esp32s3_touch_&lt;panel size&gt;</code>, with lower case letters, digits and <code>_</code>. <strong>The name can never change later</strong>:
remotes, the update server and the web installer find their firmware with it. No name may be the start of another name
followed by <code>-</code>.</p>
<p>Here is a file with every entry. Leave out what the board does not have: a whole section, or a single entry that is marked
&quot;optional&quot;. An entry with a wrong name, a missing one, or a pin that cannot work stops the build with a message.</p>
<pre><code class="language-toml">description = &quot;Example, round 1.43 inch AMOLED&quot;
release = false          # true: part of releases and nightly builds, see step 5

[module]                 # How the ESP32-S3 module is made. Look at its part number and data sheet.
flash = &quot;qio&quot;            # &quot;qio&quot; is faster and needs all four data lines. &quot;dio&quot; always works
psram = &quot;octal&quot;          # &quot;octal&quot; for modules with R8 in the name, &quot;quad&quot; for R2
code_in_psram = true     # Runs the program from PSRAM. true with octal PSRAM, false with quad PSRAM
console = &quot;usb&quot;          # &quot;usb&quot;: the USB port of the chip. &quot;uart&quot;: a USB-to-serial chip at GPIO 43 and 44

[i2c]                    # The bus of touch, charger, motion sensor and vibration
sda = 47
scl = 48

[display]
driver = &quot;co5300&quot;        # &quot;gc9a01&quot;, &quot;sh8601&quot; or &quot;co5300&quot;
shape = &quot;round&quot;          # &quot;round&quot; or &quot;square&quot;: also a rectangle is &quot;square&quot;
width = 466              # Visible pixels
height = 466
x_gap = 6                # Optional. First visible column and row in the memory of the panel. A wrong value shows as
y_gap = 0                # a stripe of random colours at an edge
clock = 10
select = 9
reset = 21               # Optional
te = 41                  # Optional. TE of the panel: it marks the start of a new picture. Only used with a framebuffer
framebuffer = false      # Optional. Draws whole pictures in PSRAM first. Only for chips with fast PSRAM
data = [11, 12, 13, 14]  # AMOLED only: SDIO0 to SDIO3
# mosi = 11              # LCD only, in place of \`data\`
# dc = 8                 # LCD only
backlight = 42           # Optional. LCD: dims the light. AMOLED: turns the power of the panel on
backlight_on_level = 1   # Optional. 0 if a low level turns the light on

[touch]
driver = &quot;ft3168&quot;        # &quot;cst816s&quot;, &quot;ft3168&quot; or &quot;cst9217&quot;
interrupt = 4            # Optional
reset = 5                # Optional

[power]
driver = &quot;sy6970&quot;        # &quot;sy6970&quot;, &quot;axp2101&quot;, or &quot;adc&quot; without a charger chip
interrupt = 6            # Optional. INT of the charger
battery = 1              # With &quot;adc&quot;: the GPIO of the voltage divider. It is a GPIO, not an ADC channel
battery_divider = 3      # With &quot;adc&quot;: battery voltage divided by the voltage at the pin
input_detection = true   # Optional, SY6970: false if D+ and D- of the charger are not connected
ir_compensation_mohm = 80     # Optional, SY6970: resistance between charger and battery. 0 if nobody measured it
ir_compensation_max_mv = 128  # Optional, SY6970

[input]                  # The pins of a new remote. The user can change them in the settings
button = 16              # Optional, but the remote cannot turn on without one
button_level = 0         # Optional. Level of a pressed button
joystick_x = 2           # Optional
joystick_y = 3           # Optional
invert_x = false         # Optional
invert_y = false         # Optional
double_press = &quot;menu&quot;    # Optional, or &quot;none&quot;: a double press of the button on the stats page of a new remote

[button2]                # Optional: another button. [button3] is the same for a third one. They cannot wake the remote
pin = 0
on_level = 0             # Optional. Level of a pressed button
name = &quot;Side button&quot;     # The settings page of the button has this name
press = &quot;menu&quot;           # On a new remote: &quot;menu&quot;, &quot;next_stat&quot;, &quot;button_z&quot;, &quot;select&quot;, &quot;button_c&quot; or &quot;none&quot;, see joystick-navigation.md
double_press = &quot;none&quot;    # Optional
double_hold = &quot;none&quot;     # Optional: the second press is held
long_press = &quot;none&quot;      # Optional

[imu]
driver = &quot;qmi8658&quot;
address = 0x6B           # Optional, default 0x6A. Depends on the SA0 pin. Must be 0x6B next to a SY6970
interrupt = 8            # Optional
swap_xy = false          # Optional. How the chip is mounted, see step 4
invert_x = false         # Optional
invert_y = false         # Optional
invert_z = false         # Optional

[haptic]
driver = &quot;drv2605&quot;
enable = 45              # Optional

[buzzer]
pin = 46
on_level = 1             # Optional

[leds]
pin = 38
count = 4                # Optional, default 1

[acc1]                   # A power switch that is on while the remote is on, for example for a button light
pin = 39
on_level = 1             # Optional

[acc2]                   # The same, with a brightness that the user can set
pin = 40
on_level = 0             # Optional
brightness = 20          # Optional. Percent on a new remote
</code></pre>
<p><code>firmware/crates/board/board_file.rs</code> reads the file and has the exact rules.</p>
<h3 id="extend-a-base">Extend a base</h3>
<p>Several remotes can share the same hardware. What they have in common is then in <code>firmware/boards/base/&lt;name&gt;.toml</code>, and each
of them only has the rest. This is a whole file for a remote with the CowESP:</p>
<pre><code class="language-toml">extends = &quot;cowesp_esp32s3&quot;
description = &quot;Example, round 1.43 inch AMOLED on a CowESP&quot;
release = false
leds = false             # The base has LEDs, this remote does not

[display]
driver = &quot;co5300&quot;
shape = &quot;round&quot;
width = 466
height = 466

[touch]
driver = &quot;ft3168&quot;

[input]
joystick_y = 9           # In place of the pin of the base. The button stays
</code></pre>
<ul>
<li>An entry of the board replaces the same entry of the base. All others stay, also those of the same section.</li>
<li><code>&lt;section&gt; = false</code> leaves out a whole section. It must stand above the first <code>[section]</code>.</li>
<li>A base only has sections: no <code>description</code>, no <code>release</code>, and no base of its own.</li>
<li>The checks look at the result, so a base can be incomplete. It is not a board: nothing is built for it alone.</li>
<li><strong>A change in a base changes every remote that extends it.</strong> Put only what is on the shared hardware into it.</li>
</ul>
<p><strong>Bootloader.</strong> <code>flash</code> and <code>console</code> also choose the bootloader, for example <code>firmware/bootloader/qio-usb.bin</code>. All four
exist, so you do not need ESP-IDF. An update over the air never replaces the bootloader. So get <code>flash</code> right before the
first remote leaves your desk. If you are not sure, take <code>&quot;dio&quot;</code>. <code>qio-uart.bin</code> was never used on a real remote.</p>
<h2 id="3-test-on-the-computer">3. Test on the computer</h2>
<pre><code class="language-sh">export PUBMOTE_BOARD=&lt;board&gt;       # PowerShell: $env:PUBMOTE_BOARD = &quot;&lt;board&gt;&quot;
cd firmware
cargo test --workspace             # All tests with the values of this board
cd ..
python firmware/simulator/simulator.py run --board &lt;board&gt;
python firmware/tools/build.py &lt;board&gt;
</code></pre>
<ul>
<li>The tests check the board file, the pins that the user may choose, and that the code works with the features of the
board. Some tests compare with recorded data of older boards. They skip a new board and say so.</li>
<li><code>build.py</code> fails if the image or a stack is too large.</li>
<li>A panel with a new size: look at every page. <code>python firmware/simulator/simulator.py capture --board &lt;board&gt;</code> writes
pictures of all of them to <code>build/simulator/snapshots</code>. Panels with 240 x 240, 466 x 466 and 410 x 502 pixels are known to
look right.</li>
</ul>
<p>A pull request then builds and tests the board in jobs of its own. You do not need to change a workflow.</p>
<h2 id="4-test-on-the-remote">4. Test on the remote</h2>
<p>Keep the remote away from a board that can move until all of this works.</p>
<ol>
<li>Flash the <a href="/docs/hardware-tests/">self-test image</a> with <code>--selftest --merged</code>. It checks memory, flash, panel, touch, stick,
button, motion sensor, charger, vibration, buzzer, LED and radio, and says which part does not answer.</li>
<li><strong>Black screen:</strong> check <code>backlight</code> and the pins of the panel. <strong>Stripe at an edge:</strong> change <code>x_gap</code> or <code>y_gap</code>.
<strong>Wrong colours or a picture that jumps:</strong> the <code>driver</code> is probably the wrong one of SH8601 and CO5300.</li>
<li><strong>Touch</strong> must react at the finger. If nothing happens, check <code>reset</code> and the address in the self-test log.</li>
<li><strong>Motion sensor:</strong> open the Motion page and lay the remote flat with the screen up. If it says &quot;Turn it over&quot;, set
<code>invert_z</code>. Then tilt the remote. If the bubble moves along the wrong direction, set <code>swap_xy</code>. If it moves to the lower
side, set <code>invert_x</code> or <code>invert_y</code>. You can try these three under <strong>Details</strong>.</li>
<li><strong>Battery:</strong> compare the voltage in the self-test log with a multimeter. If it is wrong, correct <code>battery_divider</code>. Then
charge the remote and watch the charging page.</li>
<li><strong>Stick:</strong> calibrate it, and check that neutral, full forward and full backward are right. Then change <code>invert_y</code> if forward
is backward.</li>
<li><strong>Sleep:</strong> turn the remote off and on with the button at least ten times, also on the charger.</li>
<li>Do the rest of the <a href="/docs/hardware-tests/">hardware tests</a>, then a test with a board whose wheels are off the ground.</li>
</ol>
<h2 id="5-release-it">5. Release it</h2>
<p>Set <code>release = true</code>. The next release and the nightly builds then contain the board, and the web installer and the update
page find it by its name. Before that, check:</p>
<ul>
<li>[ ] All steps of the hardware tests passed on a real remote.</li>
<li>[ ] An update over the air works, in both directions between two builds.</li>
<li>[ ] <code>flash</code> and <code>console</code> are final, because of the bootloader.</li>
<li>[ ] The name is final.</li>
<li>[ ] The list of supported hardware in the <a href="https://github.com/techfoundrynz/Pubmote/blob/master/README.md" target="_blank" rel="noopener noreferrer">README</a> has the board, and an assembly guide is in <code>docs/builds/</code> if
others should build it.</li>
</ul>
<p><a href="/docs/releases/">Releases</a> describes how a release is made.</p>
<h2 id="6-add-a-driver-for-a-new-chip">6. Add a driver for a new chip</h2>
<p>A driver is a file in <code>firmware/crates/drivers/src/</code>. It only knows the bus, not the board: it gets an <code>I2c</code> from
<code>embedded-hal-async</code> (or the <code>Lcd</code> of a panel) and its pins. So its tests can run it with a simulated chip.</p>
<ol>
<li>
<p>Write the driver next to a similar one: <code>axp2101.rs</code> is the shortest charger, <code>cst816s.rs</code> the shortest touch controller.
Write down where the register values come from, and why.</p>
</li>
<li>
<p>Add it to the enum that chooses the driver:</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Part</th>
<th>Where</th>
</tr>
</thead>
<tbody>
<tr>
<td>Panel</td>
<td><code>PanelKind</code> and <code>Controller</code> in <code>drivers/src/panel.rs</code></td>
</tr>
<tr>
<td>Touch</td>
<td><code>TouchKind</code> and <code>Touch</code> in <code>drivers/src/touch.rs</code></td>
</tr>
<tr>
<td>Charger</td>
<td><code>Charger</code> in <code>services/src/charge/charge_driver.rs</code></td>
</tr>
<tr>
<td>Motion sensor</td>
<td><code>services/src/imu.rs</code>, which uses the QMI8658 directly today</td>
</tr>
<tr>
<td>Vibration</td>
<td><code>services/src/haptic.rs</code>, which uses the DRV2605 directly today</td>
</tr>
</tbody>
</table></div>
</li>
<li>
<p>Add its name to <code>firmware/crates/board/board_file.rs</code>: the enum of the section, a constant such as <code>TP_CST816S</code> in
<code>constants</code>, and the I2C address in <code>check</code>.</p>
</li>
<li>
<p>Test it: <code>drivers/tests/sensors_test.rs</code>, <code>sy6970_test.rs</code> and <code>panel.rs</code> show how a simulated chip answers. Test errors of
the bus too: the remote must keep working without the chip.</p>
</li>
<li>
<p>Add a simulated chip to <code>firmware/simulator/src/devices.rs</code> and <code>hardware.rs</code>, so that the simulator can run the board.</p>
</li>
<li>
<p>Add a line to the table in step 1 of this page.</p>
</li>
</ol>
<p><code>python firmware/tests/tools/check_boundaries.py</code> checks that the driver does not use something from a higher layer.</p>
`,headings:[{id:"1-check-the-hardware",title:"1. Check the hardware",level:2},{id:"2-write-the-board-file",title:"2. Write the board file",level:2},{id:"extend-a-base",title:"Extend a base",level:3},{id:"3-test-on-the-computer",title:"3. Test on the computer",level:2},{id:"4-test-on-the-remote",title:"4. Test on the remote",level:2},{id:"5-release-it",title:"5. Release it",level:2},{id:"6-add-a-driver-for-a-new-chip",title:"6. Add a driver for a new chip",level:2}]};export{e as default};
