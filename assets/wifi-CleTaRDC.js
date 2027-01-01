const t={source:"docs/wifi-menu.md",route:"wifi",title:"Wi-Fi",group:"Using your remote",description:"Join a network and type its password on the remote.",html:`<p><strong>Menu &gt; Settings &gt; Wi-Fi</strong> finds networks and saves one of them. <a href="/docs/ota/">Updates over the air</a> and the web tool use
the same saved network.</p>
<ul>
<li><strong>Scan networks</strong> lists the networks nearby, the strongest first. Tap one to connect. A network without a password
connects at once.</li>
<li><strong>Other network</strong> is for a hidden one: type its name, then its password.</li>
<li>The saved network is at the top. Tap it to connect again, or choose <strong>Forget saved network</strong>.</li>
</ul>
<p>A network is saved once the remote is connected. Networks that only allow WPA3 do not work. Those that also allow
WPA2 do.</p>
<p>If a connection fails, a dialog tells you. When the password did not work, <strong>Edit password</strong> opens the keyboard with
what you typed.</p>
<h2 id="wi-fi-and-the-board">Wi-Fi and the board</h2>
<p>The remote has one radio. <strong>Scanning or connecting ends the link to your board.</strong> Opening the page and typing do not.</p>
<ul>
<li><strong>Back</strong> stops Wi-Fi and starts the link to the board again (Bluetooth or ESP-NOW). It connects if it was
connected or connecting before. If you had disconnected the board, it stays so.</li>
<li>If that fails, the page stays open. Press Back again to retry.</li>
<li>The Update page works in the same way. If no network is saved, its button <strong>Set up Wi-Fi</strong> opens this menu, and
Back leads to the update again.</li>
<li>While the radio changes over, a page with an animation blocks all input, for at least half a second.</li>
</ul>
<h2 id="keyboard">Keyboard</h2>
<ul>
<li>Tap a key several times to go through its letters. After a pause of one second, the next tap types a new letter.</li>
<li><strong>abc / ABC</strong> changes between small and capital letters.</li>
<li>The key at the bottom left changes between letters, digits and symbols: <strong>123</strong>, <strong>#+=</strong>, <strong>abc</strong>.</li>
<li>Hold <strong>Del</strong> to delete more.</li>
<li><strong>Done</strong> accepts. The arrow at the top goes back without a change.</li>
<li>A password shows as stars until you press <strong>Show</strong>.</li>
<li>It also works with the stick, see <a href="/docs/stick-navigation/">Joystick navigation</a>.</li>
</ul>
<p>A name has up to 32 bytes. A password has 8 to 63 bytes, or 64 hexadecimal digits, or is empty for an open network.
The keyboard only types ASCII. Other letters that are already in the text stay, and can be deleted.</p>
<h2 id="in-the-code">In the code</h2>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Part</th>
<th>File in <code>firmware</code></th>
</tr>
</thead>
<tbody>
<tr>
<td>Page</td>
<td><code>slint/ui/wifi.slint</code>, <code>crates/screens/src/screens/wifi_screen.rs</code></td>
</tr>
<tr>
<td>Keyboard, not tied to Wi-Fi</td>
<td><code>slint/ui/keyboard.slint</code>, <code>crates/core/src/keypad.rs</code></td>
</tr>
<tr>
<td>Handing over the radio</td>
<td><code>crates/services/src/radio_session.rs</code></td>
</tr>
<tr>
<td>Wi-Fi</td>
<td><code>crates/net/src/wifi.rs</code>, <code>crates/hal/src/esp/wifi_sta.rs</code></td>
</tr>
</tbody>
</table></div>
<p>Tests: <code>crates/screens/tests/network_screens.rs</code>, <code>crates/core/tests/keypad.rs</code>,
<code>crates/services/tests/radio_session_test.rs</code> and <code>crates/net/tests/wifi.rs</code>. The <a href="/docs/simulator/">simulator</a> has
networks to try it with.</p>
`,headings:[{id:"wi-fi-and-the-board",title:"Wi-Fi and the board",level:2},{id:"keyboard",title:"Keyboard",level:2},{id:"in-the-code",title:"In the code",level:2}]};export{t as default};
