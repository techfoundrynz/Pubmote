const t={source:"docs/known-issues.md",route:"known-issues",title:"Known issues",group:"For developers",description:"What the firmware does wrong or cannot do today.",html:`<p>What the firmware does wrong or cannot do today. Paths start at <code>firmware/crates</code>.</p>
<p>If you fix one, remove it here. For everything between the stick and the board, add a test that shows the new behaviour.</p>
<h2 id="worth-knowing">Worth knowing</h2>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Issue</th>
<th>Where</th>
<th>Effect</th>
</tr>
</thead>
<tbody>
<tr>
<td><strong>A Bluetooth board that offers no way to write looks connected</strong></td>
<td><code>control/src/comms_ble.rs</code>, <code>setup</code></td>
<td>Telemetry works, but the board never gets the stick. Only a board with a damaged Bluetooth service does that</td>
</tr>
<tr>
<td><strong>No WPA3-only and no &quot;Enhanced Open&quot; Wi-Fi</strong></td>
<td>Espressif's Wi-Fi libraries</td>
<td>Only updates need Wi-Fi. <a href="/docs/design-choices/#wi-fi-and-updates">Why, and the ways out</a></td>
</tr>
<tr>
<td><strong>No way back by itself after a bad update</strong></td>
<td>the <a href="/docs/design-choices/#bootloader">bootloader</a></td>
<td>If a new version cannot start, only USB helps</td>
</tr>
<tr>
<td><strong>A plain charger does not count as power on boards without a charger chip</strong></td>
<td><code>services/src/powermanagement.rs</code></td>
<td>With an empty battery these remotes turn off although they charge. Charging goes on while they are off. A computer on the USB port counts, but not on the avaspark, whose console is not on USB</td>
</tr>
<tr>
<td><strong>Going back to firmware 0.12 right after a power loss can lose boards or calibration</strong></td>
<td><code>hal/src/nvs_flash</code></td>
<td>Only if the power failed during a save, and the old firmware starts before this one has started once. Then the old firmware deletes the record. This firmware repairs it</td>
</tr>
<tr>
<td><strong>Slint and <code>rustls</code> keep some counters in PSRAM</strong></td>
<td>their crates</td>
<td>The atomic instruction of the ESP32-S3 does not work there. No fault was seen, but nobody knows what it can do. Our own code <a href="/docs/design-choices/#memory">avoids it</a></td>
</tr>
</tbody>
</table></div>
<h2 id="radio">Radio</h2>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Issue</th>
<th>Where</th>
<th>Effect</th>
</tr>
</thead>
<tbody>
<tr>
<td>A Bluetooth link that ends within its first two round trips is not always tried again</td>
<td><code>control/src/comms_ble.rs</code>, <code>connect</code></td>
<td>The remote shows &quot;connecting&quot; until it gives up after 30 s. Connect again by hand</td>
</tr>
<tr>
<td>If the user changes the board while a Bluetooth link starts, the link to the old board is accepted</td>
<td><code>control/src/comms_ble.rs</code>, <code>on_connected</code></td>
<td>The gap is short</td>
</tr>
<tr>
<td>A Bluetooth connection right after a disconnection can wait 2 s</td>
<td><code>control/src/comms_ble.rs</code>, <code>on_connect_failed</code></td>
<td>A delay</td>
</tr>
<tr>
<td>After a failed change between ESP-NOW and Bluetooth, the new link stays selected</td>
<td><code>control/src/comms.rs</code>, <code>comms_select_driver</code></td>
<td>The next try does not change back first</td>
</tr>
<tr>
<td>With a remote connected over Bluetooth, the Float Accessories page can change between &quot;Connected&quot; and &quot;Connecting&quot;</td>
<td>firmware of the VESC Express</td>
<td>The control of the board is not affected. The VESC Express sends its answers to the link that spoke last, which is mostly the remote. <a href="https://github.com/vedderb/vesc_express/pull/142" target="_blank" rel="noopener noreferrer">vesc_express#142</a> solves it</td>
</tr>
<tr>
<td>Over Bluetooth, the stick reaches a VESC Express unevenly while its Wi-Fi access point is on</td>
<td>firmware of the VESC Express</td>
<td>Both share one radio, so in every 101 ms there are 30 to 40 ms without Bluetooth packets. A changing stick arrives 20 ms later on average and 60 ms at worst, but nothing is lost. Without Wi-Fi the pauses are gone</td>
</tr>
<tr>
<td>A radio keeps 21 KB (Wi-Fi, ESP-NOW) or 29 KB (Bluetooth) of internal RAM after its first use</td>
<td><code>hal/src/esp/heap.rs</code>, <code>RADIO_BLOCKS</code></td>
<td>Until the next restart. The other radio uses most of it again</td>
</tr>
</tbody>
</table></div>
<h2 id="charger-sound-vibration-sensors">Charger, sound, vibration, sensors</h2>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Issue</th>
<th>Where</th>
<th>Effect</th>
</tr>
</thead>
<tbody>
<tr>
<td>The battery reads 4844 mV when the SY6970 does not answer</td>
<td><code>drivers/src/sy6970.rs</code>, <code>power_state</code></td>
<td>100 %, not &quot;unknown&quot;</td>
</tr>
<tr>
<td>The start of the SY6970 turns its 5 V output on for a moment</td>
<td><code>drivers/src/sy6970.rs</code>, <code>configure</code></td>
<td>The next write turns it off. It was taken over from the library XPowersLib</td>
</tr>
<tr>
<td>A failed cut-off of an empty battery is not reported</td>
<td><code>services/src/charge/charge_driver.rs</code>, <code>enter_protection_mode</code></td>
<td>The remote stays on and tries again at each round</td>
</tr>
<tr>
<td>Touch controllers stay awake in deep sleep, and so does the GC9A01 panel</td>
<td><code>drivers/src/touch.rs</code>, <code>drivers/src/panel.rs</code></td>
<td>Costs some battery, not measured</td>
</tr>
<tr>
<td>Tones below 77 Hz fail while another PWM output runs, such as the button light of the Pingumote</td>
<td><code>hal/src/ledc_clock.rs</code></td>
<td>The tone before is played. Only a game can ask for such tones</td>
</tr>
<tr>
<td>Single tones and melodies each remember only their own last frequency</td>
<td><code>core/src/buzzer.rs</code></td>
<td>After a change between the two, the first tone can have the wrong pitch</td>
</tr>
<tr>
<td>A failed calibration of the vibration chip counts as success</td>
<td><code>drivers/src/drv2605.rs</code>, <code>init</code></td>
<td>No vibration, and the only sign is <code>Calibration failed</code> in the log</td>
</tr>
<tr>
<td>A failed reading of the motion sensor looks like a tap</td>
<td><code>drivers/src/qmi8658.rs</code>, <code>get_data</code></td>
<td>An error can count as a double tap, which starts the auto-off time again</td>
</tr>
</tbody>
</table></div>
<h2 id="screens-and-console">Screens and console</h2>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Issue</th>
<th>Where</th>
<th>Effect</th>
</tr>
</thead>
<tbody>
<tr>
<td>A pairing code above 2,147,483,647 shows as a negative number</td>
<td><code>screens/src/ui/pairing_feedback.rs</code></td>
<td>The number can differ from the one that the board shows</td>
</tr>
<tr>
<td>The message about a receiver that is too old shows only 8 bits of its version</td>
<td><code>control/src/receiver.rs</code></td>
<td>Version 257 would show as 1. The check itself is right</td>
</tr>
<tr>
<td>&quot;8–63 password bytes&quot; shows a gap</td>
<td><code>screens/src/screens/wifi_screen.rs</code>, <code>editor_done</code></td>
<td>The font has no long dash</td>
</tr>
<tr>
<td>The motion page has no name for a double tap</td>
<td><code>screens/src/screens/imu_calibration_screen.rs</code></td>
<td>It shows &quot;Unknown&quot;</td>
</tr>
<tr>
<td>The console on USB always uses the simple mode</td>
<td><code>services/src/console.rs</code>, <code>probe</code></td>
<td>No history and no completion. The answer of a smart terminal ends up in front of the first command, and the start waits 500 ms</td>
</tr>
<tr>
<td>More than 1 KB sent to the USB console without waiting for answers can arrive damaged</td>
<td><code>hal/src/esp/console.rs</code></td>
<td>What does not fit into the buffer waits in the hardware, where a request of the PC for the name of the device overwrites 10 bytes. <code>install_game.py</code> waits for each answer</td>
</tr>
<tr>
<td>The console drops letters that are not ASCII</td>
<td><code>core/src/line_editor.rs</code>, <code>finish</code></td>
<td>A Wi-Fi name such as <code>Café</code>, saved with the web tool, loses the <code>é</code>. Choose the network on the remote instead</td>
</tr>
<tr>
<td>&quot;Waiting for button release before sleep...&quot; comes every 10 ms</td>
<td><code>services/src/powermanagement.rs</code>, <code>enter_sleep_internal</code></td>
<td>Fills the log while the button is held</td>
</tr>
<tr>
<td>A panic text names the source file with its path on the build computer</td>
<td>the compiler</td>
<td><code>trim-paths</code> of Cargo would remove it, but is not stable yet</td>
</tr>
</tbody>
</table></div>
<h2 id="tools">Tools</h2>
<ul>
<li><strong><code>mklittlefs</code> cannot read a games partition any more after a remote wrote to it.</strong> It only knows version 2.0 of
the format, the remote writes 2.1. The other direction works, so the package can be made with it.</li>
<li><strong><code>esp-coredump</code> shows no names of threads</strong>, because it looks for those of FreeRTOS.</li>
</ul>
`,headings:[{id:"worth-knowing",title:"Worth knowing",level:2},{id:"radio",title:"Radio",level:2},{id:"charger-sound-vibration-sensors",title:"Charger, sound, vibration, sensors",level:2},{id:"screens-and-console",title:"Screens and console",level:2},{id:"tools",title:"Tools",level:2}]};export{t as default};
