const t={source:"docs/charging.md",route:"charging",title:"Charging and power",group:"Using your remote",description:"Charge page, sleep, turning the remote off, and shipping mode.",html:`<p>What the remote does with USB power and its battery. The boards differ:</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Board</th>
<th>Charger chip</th>
<th>Sees USB power</th>
<th>Starts when USB is connected</th>
<th>Shows charging current</th>
<th>Shipping mode</th>
</tr>
</thead>
<tbody>
<tr>
<td>Pingumote</td>
<td>SY6970</td>
<td>yes</td>
<td>yes</td>
<td>yes</td>
<td>yes</td>
</tr>
<tr>
<td>Waveshare 2.06</td>
<td>AXP2101</td>
<td>yes</td>
<td>no</td>
<td>no</td>
<td>no</td>
</tr>
<tr>
<td>Avaspark, Leafblaster</td>
<td>none</td>
<td>no</td>
<td>no</td>
<td>no</td>
<td>no</td>
</tr>
</tbody>
</table></div>
<p>A star (*) marks what needs a board that sees USB power.</p>
<ul>
<li><a href="#charge-page">Charge page</a></li>
<li><a href="#led">LED</a></li>
<li><a href="#time-left">Time left</a></li>
<li><a href="#on-off-and-wake">On, off and wake</a></li>
<li><a href="#empty-battery">Empty battery</a></li>
<li><a href="#extras-and-shipping-mode">Extras and shipping mode</a></li>
<li><a href="#if-it-does-not-charge">If it does not charge</a></li>
<li><a href="#checks-on-a-remote">Checks on a remote</a></li>
<li><a href="#in-the-code">In the code</a></li>
</ul>
<h2 id="charge-page">Charge page</h2>
<p>Only on boards that see USB power. It shows the battery in percent and <strong>Charging</strong>, <strong>Charged</strong> or <strong>Power
connected</strong>, and the charging current if the chip measures it. The Pingumote also says <strong>Battery not detected</strong>.</p>
<p><strong>It opens</strong> once each time you connect USB.</p>
<ul>
<li>Not while the stats page is linked to a board, or tries to be. Leaving that page would take away the control of
the board. The charge page comes when you disconnect or open the menu.</li>
<li>Not over settings, calibration, games, pairing, Wi-Fi, updates or a dialog. It comes when you are back on the
stats page or the menu.</li>
<li>Not if USB was already connected at a normal start. Only if the charger started the remote.</li>
</ul>
<p><strong>It closes</strong> with a tap, and does not come back until you connect USB again. It also closes when you unplug.</p>
<p><strong>The display goes dark after 30 seconds</strong>, to save the panel. The first tap only turns it on again, for another 30
seconds. On remotes with a motion sensor, moving the remote does the same: a change of 0.2 g for about 50 ms. Lying
still or a single knock does not. Your brightness setting does not change.</p>
<h2 id="led">LED</h2>
<p>While the page is open, also when it is dark:</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>LED</th>
<th>Meaning</th>
</tr>
</thead>
<tbody>
<tr>
<td>Amber, slowly up and down</td>
<td>Charging</td>
</tr>
<tr>
<td>Green</td>
<td>Full</td>
</tr>
<tr>
<td>Weak amber</td>
<td>USB power, but not charging</td>
</tr>
</tbody>
</table></div>
<p>If the LED is off in the settings, it stays off.</p>
<h2 id="time-left">Time left</h2>
<p>The page can show <strong>About ... min remaining</strong>, in steps of five minutes. The remote learns this from complete
charges, so it shows nothing at first. You do not enter a battery size.</p>
<ul>
<li>It needs a chip that measures the charging current, so today only the Pingumote shows it.</li>
<li>It compares voltage and current with earlier charges, 15 seconds after the start of a charge.</li>
<li>It learns when the charger says &quot;full&quot;, also with the page closed. A charge that was interrupted or had a fault
does not count.</li>
<li>Newer charges count more. If the times are very different, for example with a new battery, it starts from zero.</li>
<li><strong>Factory reset</strong> clears what it has learned.</li>
</ul>
<p>It is an estimate from the past, not a promise.</p>
<h2 id="on-off-and-wake">On, off and wake</h2>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Action</th>
<th>Effect</th>
</tr>
</thead>
<tbody>
<tr>
<td>Hold the button for 0.5 s</td>
<td>On. A shorter press does nothing, and the display stays dark</td>
</tr>
<tr>
<td>Hold the button for 1 s</td>
<td>Off, but never while the board is running</td>
</tr>
<tr>
<td>Hold the button for 10 s</td>
<td>Off, also if a part of the firmware hangs. While the board is running, only after 1 s without telemetry</td>
</tr>
<tr>
<td>Connect USB while it is off *</td>
<td>On, with the charge page</td>
</tr>
<tr>
<td>Unplug before you tap the charge page *</td>
<td>Off again, if USB had started it. After a tap it stays on</td>
</tr>
<tr>
<td>Turn off with USB connected *</td>
<td>Off. The end of a charge or a fault does not start it. Unplug and connect USB to start it</td>
</tr>
</tbody>
</table></div>
<p>If button and charger come together, the button counts.</p>
<p>The 0.5 s are measured by the low-power coprocessor (ULP) from the first moment on, while the main processor still
starts. So you can let go before the display shows something. After a press that was too short, the remote sleeps
again before it touches charger, haptic motor or display. Without a clear result, it stays off.</p>
<h2 id="empty-battery">Empty battery</h2>
<p>Below 3.0 V without USB power, the remote beeps. With the SY6970, it then cuts the battery off, and USB starts it
again. The other boards turn off after 5 seconds of low voltage. <strong>While the board is running, they only beep</strong>, and
turn off after the ride. See <a href="/docs/design-choices/#power">Design choices</a>.</p>
<h2 id="extras-and-shipping-mode">Extras and shipping mode</h2>
<p>Tap the version on the About page five times to open <strong>Extras</strong>: factory reset, shipping mode, a test for display
and touch, and the games.</p>
<p><strong>Shipping mode</strong> (Pingumote) cuts the battery off, for storage or a parcel. Unplug USB first. The remote saves its
settings and turns off. USB starts it again. If USB is connected meanwhile or the charger chip does not answer, the
remote starts again and shows a message.</p>
<h2 id="if-it-does-not-charge">If it does not charge</h2>
<p>Look <strong>before</strong> you unplug or restart, because that can clear the cause.</p>
<ol>
<li>
<p>Open <strong>Menu &gt; About</strong>, swipe to the last page and scroll to the battery. Note voltage, state and current.</p>
</li>
<li>
<p>With the SY6970, the last part has more:</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Row</th>
<th>Meaning</th>
</tr>
</thead>
<tbody>
<tr>
<td>USB power</td>
<td>The chip sees a good supply</td>
</tr>
<tr>
<td>Source</td>
<td>What it takes the supply for</td>
</tr>
<tr>
<td>Charge enabled, Mode</td>
<td>Whether it may charge. <code>Normal</code> is right</td>
</tr>
<tr>
<td>Input limit, Input regulation</td>
<td>How much current it may take, and whether a weak supply or cable holds it back</td>
</tr>
<tr>
<td>Fault now, Last fault</td>
<td>The last fault since the start</td>
</tr>
<tr>
<td>Sample age</td>
<td>How old the values are</td>
</tr>
<tr>
<td>Temperature</td>
<td>Of the sensor on the board. The battery can be cooler</td>
</tr>
</tbody>
</table></div>
</li>
<li>
<p>Connect a computer and run <code>diagnostics</code> in the <a href="/docs/development/#log-and-console">console</a>. When power is there
but charging does not start, the firmware writes the registers of the chip to the log by itself.</p>
</li>
</ol>
<p>With the SY6970, the page also says why it charges slowly or not at all:</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Text</th>
<th>Meaning</th>
</tr>
</thead>
<tbody>
<tr>
<td><strong>Charging slowly</strong>, Remote is warm</td>
<td>Above about 50 °C, it charges with 512 mA and not with 1024 mA, until it is below 47 °C</td>
</tr>
<tr>
<td><strong>Charging paused</strong>, Remote is warm</td>
<td>Above about 60 °C</td>
</tr>
<tr>
<td><strong>Charging paused</strong>, Remote is cold</td>
<td>Below about 0 °C</td>
</tr>
<tr>
<td><strong>Battery not detected</strong></td>
<td>The plug of the battery is loose, or its own protection has cut it off</td>
</tr>
</tbody>
</table></div>
<p>While the chip charges, it shows about 4.2 V even without a battery. So when no current flows for 5 seconds, charging
stops for 1.5 seconds, and the voltage shows whether there is one. Without one, it tries to charge every 30 seconds.</p>
<h2 id="checks-on-a-remote">Checks on a remote</h2>
<p>For a Pingumote, after a change of this part:</p>
<ol>
<li>Plug in while on Stats or Menu: the charge page appears, and the percentage changes.</li>
<li>Tap: the page before returns. The remote goes on charging, and the charge page does not come back.</li>
<li>Unplug and plug in: it appears again.</li>
<li>Turn off on battery, then plug in: it starts without the button and shows the splash screen, then the charge page.</li>
<li>Turn off while plugged in: it stays off. Unplug: the display stays off. Plug in: it starts.</li>
<li>Holding the button still starts it.</li>
<li>Plug in while the stats page controls a board: the page stays, and control goes on. Disconnect or open the menu:
the charge page appears. If you unplug before that, it does not.</li>
<li>Start it by plugging in, do not tap, unplug: it turns off. Do it again with a tap first: it stays on. Start it
with the button while it charges, unplug: it stays on.</li>
<li>Flash or reset it with USB connected: no charge page. Unplug and plug in: it appears.</li>
<li>With high and with low brightness: the page has this brightness, and is dark after 30 seconds. One tap: on for
another 30 seconds. Unplug or tap again: display and LED are as before. Also unplug while it is dark.</li>
<li>LED as in the table above, also while the display is dark. With the LED off in the settings, it stays off.</li>
<li>Leave it still for 30 seconds: dark. Pick it up: on, and dark again after 30 seconds. If USB had started it,
unplugging still turns it off.</li>
</ol>
<p>Shipping mode: unplug USB, open it and cancel: the remote stays on. Confirm: it is off. USB starts it, and the
settings are still there. Connect USB while the dialog is open: it must refuse. The current in storage has not been
measured.</p>
<h2 id="in-the-code">In the code</h2>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Part</th>
<th>File in <code>firmware/crates</code></th>
</tr>
</thead>
<tbody>
<tr>
<td>When the page opens, darkens and turns the remote off</td>
<td><code>core/src/charge_screen_state.rs</code></td>
</tr>
<tr>
<td>Page</td>
<td><code>screens/src/screens/charge_screen.rs</code>, <code>firmware/slint/ui/charge.slint</code></td>
</tr>
<tr>
<td>Battery, off, sleep and wake</td>
<td><code>services/src/powermanagement.rs</code></td>
</tr>
<tr>
<td>Why the remote woke, empty battery</td>
<td><code>core/src/wake.rs</code>, <code>core/src/battery.rs</code></td>
</tr>
<tr>
<td>Hold of the button, measured by the ULP</td>
<td><code>services/src/wake_button_sampler.rs</code>, <code>hal/src/esp/ulp.rs</code></td>
</tr>
<tr>
<td>Charger chips</td>
<td><code>drivers/src/sy6970.rs</code>, <code>drivers/src/axp2101.rs</code>, <code>services/src/charge</code></td>
</tr>
<tr>
<td>Time left</td>
<td><code>core/src/charge_estimator.rs</code>, <code>services/src/charge/charge_time.rs</code></td>
</tr>
</tbody>
</table></div>
<p>For new boards:</p>
<ul>
<li><strong>The interrupt of the charger wakes the remote</strong> only if it is an RTC pin (GPIO 0 to 21), is given as <code>interrupt</code>
in <code>[power]</code>, and is high when the remote goes to sleep. The remote waits for that.</li>
<li><strong>Button and charger share one wake source</strong> (EXT1), which has one active level. The charger is active low. With
an active-high button the charger uses the other source (EXT0). That keeps a part of the chip powered, so sleep
takes more current.</li>
<li>The firmware remembers during sleep whether USB was connected. <strong>Only a change from &quot;no&quot; to &quot;yes&quot; starts the remote.</strong></li>
</ul>
<p>Data:
<a href="https://github.com/Xinyuan-LilyGO/LilyGo-AMOLED-Series/blob/master/datasheet/SY6970%20Datasheet.pdf" target="_blank" rel="noopener noreferrer">SY6970 datasheet</a>,
<a href="https://docs.espressif.com/projects/esp-idf/en/stable/esp32s3/api-reference/system/sleep_modes.html" target="_blank" rel="noopener noreferrer">sleep modes of the ESP32-S3</a>.</p>
`,headings:[{id:"charge-page",title:"Charge page",level:2},{id:"led",title:"LED",level:2},{id:"time-left",title:"Time left",level:2},{id:"on-off-and-wake",title:"On, off and wake",level:2},{id:"empty-battery",title:"Empty battery",level:2},{id:"extras-and-shipping-mode",title:"Extras and shipping mode",level:2},{id:"if-it-does-not-charge",title:"If it does not charge",level:2},{id:"checks-on-a-remote",title:"Checks on a remote",level:2},{id:"in-the-code",title:"In the code",level:2}]};export{t as default};
