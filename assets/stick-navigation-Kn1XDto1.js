var e={source:`docs/joystick-navigation.md`,route:`stick-navigation`,title:`Menus with the stick`,group:`Using your remote`,description:`Use the menus with the stick and the button instead of touch.`,html:`<p>All pages work with a stick and one button, so you can use the remote with gloves. Touch always works too.</p>
<h2 id="the-basics">The basics</h2>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Do</th>
<th>To</th>
</tr>
</thead>
<tbody>
<tr>
<td>Move the stick up or down</td>
<td>Go to the previous or next item. Hold it to go on: after 750 ms, then every 500 ms</td>
</tr>
<tr>
<td>Press the button</td>
<td>Use the item: press a button, turn a switch, start or end a change</td>
</tr>
<tr>
<td>Press twice</td>
<td>Go back</td>
</tr>
<tr>
<td>Hold for 1 second</td>
<td>Turn the remote off</td>
</tr>
</tbody>
</table></div>
<ul>
<li><strong>The stick needs a calibration first.</strong> Until all its directions are calibrated, it does not move through the pages.
Touch and the buttons work.</li>
<li><strong>Nothing is marked at first.</strong> The first move of the stick, or the first press, shows where you are and does
nothing else. This starts again on each page. Touch alone never shows the mark. A double press works at once.</li>
<li><strong>The way ends at the first and the last item.</strong> Lists scroll along.</li>
<li><strong>The arrow for &quot;back&quot; is above the first item.</strong> Move up once to reach it.</li>
<li>The menu and the pages with an arrow behind some lines remember their last item, until you leave them.</li>
</ul>
<p><strong>Remotes with a stick for both directions</strong> can also go left (previous) and right (next). On the keyboard, all four
directions move to the key in that direction. With one direction, the stick goes through all keys one after the
other.</p>
<h2 id="more-buttons">More buttons</h2>
<p><strong>Menu &gt; Settings &gt; Inputs &gt; Primary button</strong> says what a double press of the power button does on the Stats page, and
what it does when you hold the second press. Some remotes have one or two more buttons, or a stick or wheel that can be
pressed. Each of them has its own page below that, also for a single and a long press:</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Role</th>
<th>On Stats</th>
<th>On the other pages</th>
</tr>
</thead>
<tbody>
<tr>
<td>Menu / back</td>
<td>Opens the menu</td>
<td>Goes back. In a game it leaves the game</td>
</tr>
<tr>
<td>Next stat</td>
<td>Shows the next of the other values, as a tap on them does</td>
<td>Nothing</td>
</tr>
<tr>
<td>C button, Z button</td>
<td>The board gets this button for as long as you hold yours</td>
<td>Nothing</td>
</tr>
<tr>
<td>Select</td>
<td>Only answers a dialog</td>
<td>As a press of the power button</td>
</tr>
<tr>
<td>None</td>
<td>Nothing</td>
<td>Nothing</td>
</tr>
</tbody>
</table></div>
<ul>
<li>A press acts at once if nothing else has a role. Otherwise it waits for the release, and for 0.18 s more if there is a
double press.</li>
<li>A double press is held from 0.18 s after the second press, and a long press takes one second. The remote vibrates
again when they act.</li>
<li>What C and Z do is up to the board. Float Accessories can sound a horn with one of them. The board gets them at once,
also if the same button has other roles.</li>
<li>A press of the power button is always C for the board, and only this button turns the remote on and off.</li>
<li>The file of the board says what a new remote does, see <a href="/docs/adding-a-board/#2-write-the-board-file">Adding a board</a>.</li>
</ul>
<h2 id="what-you-feel-and-hear">What you feel and hear</h2>
<p>On remotes with a vibration motor:</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Vibration</th>
<th>When</th>
</tr>
</thead>
<tbody>
<tr>
<td>Click</td>
<td>You press the button, or tap something on the screen. A finger that scrolls or drags gives none</td>
</tr>
<tr>
<td>Light tick</td>
<td>The stick moves the mark to another item, or changes a value. None at the end of a list, and none for the first move, which only shows the mark</td>
</tr>
<tr>
<td>Soft buzz</td>
<td>You hold a key of the keyboard or the light on the Stats page, at the moment it acts</td>
</tr>
</tbody>
</table></div>
<p>Each action gives one vibration, and riding alerts come first. <strong>UI haptics</strong> under <strong>Menu &gt; Settings &gt; Sound and
vibration</strong> turns all vibrations off but the riding alerts, also those of start, power off and games.</p>
<p><strong>Connection alerts</strong> has its own switch, on at first. The remote then vibrates and gives a sound, as far as it has the
parts:</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Connection</th>
<th>Sound</th>
<th>Vibration</th>
</tr>
</thead>
<tbody>
<tr>
<td>Connected</td>
<td>Two notes up</td>
<td>Double click</td>
</tr>
<tr>
<td>Reconnecting</td>
<td>The same low note twice</td>
<td>Soft bump</td>
</tr>
<tr>
<td>Disconnected, also by you, but not when the remote turns off</td>
<td>Two notes down</td>
<td>Strong buzz</td>
</tr>
</tbody>
</table></div>
<p>The alarm of a locked board has four notes and a long vibration, again and again. A short move of the locked board gives
three clicks. <strong>Connection alerts</strong> turns off this sound too, and <strong>UI haptics</strong> these vibrations.</p>
<h2 id="changing-a-value">Changing a value</h2>
<p>Press the button on a value. Its mark gets stronger. Now the stick changes it, and another press ends the change.</p>
<ul>
<li>Up and right give more, down and left give less.</li>
<li>A choice from a list applies at once and goes back.</li>
<li><strong>Page dots</strong>: press, then down goes to the next page and up to the one before. Left and right work without a press.</li>
<li>A double press ends the change first. The next one goes back.</li>
</ul>
<h2 id="single-pages">Single pages</h2>
<ul>
<li><strong>Stats</strong>: the stick controls the board, not the page. A double press opens the menu, unless you have
<a href="#more-buttons">set it</a> to something else. A tap on the middle or on the battery shows other values.</li>
<li><strong>BMS</strong>: hold the battery of the Stats page for 0.6 seconds to open this page, if the board has a BMS. The chart
shows all cells. The longest and the shortest bar are blue, and a cell that is balancing has a yellow mark. Press on
the values to scroll them. Nothing can be changed here.</li>
<li>When you come back from the menu, the stick must first go to its middle before it controls the board again.</li>
<li><strong>Dialogs</strong> start on <strong>Cancel</strong>. While the remote is busy, it takes no input.</li>
<li><strong>Calibration of the stick</strong>: only the button works. It goes to the next step, and a double press goes back to the one
before. Nothing changes until you save.</li>
<li><strong>Motion</strong>: lay the remote flat, and press <strong>Set level</strong>. This is only needed if raising the remote does not wake its
screen.</li>
<li><strong>Boards</strong>: pressing on a board shows <strong>Connect</strong> and <strong>Delete</strong> below it. Delete asks first.</li>
<li><strong>Board lights</strong>: a tap on the light at the bottom of the Stats page turns the lights on or off, and holding it for
0.6 seconds opens the page. The light is there if the board has lights set up, and yellow while they are on. A change
applies at once, and the board saves it.</li>
<li><strong>Board lock</strong> in the menu locks a board with Float Accessories 4.7.0 or newer and Refloat, or unlocks it. It does
not work while riding.</li>
<li><strong>Board locked</strong> covers all other pages while the board is locked. Hold <strong>Hold to unlock</strong> with a finger for a second,
or with the button for half a second: held for a second, the button turns the remote off. <strong>Close</strong> leads to the other
pages until the next alarm, and the Stats page then shows <strong>LOCKED</strong>, <strong>MOVED</strong> or <strong>ALARM</strong>.</li>
<li><strong>Board alarm</strong> is the same page in red, while someone moves the locked board. The remote rings and vibrates until you
press <strong>Stop alarm</strong> or unlock the board. <strong>Stop alarm</strong> also stops that of the board, which stays locked and watches
again after five seconds. All of this needs the remote to be on and in range. A remote that connects after the alarm shows <strong>Board locked</strong> with &quot;Its alarm went off.&quot;</li>
<li><strong>Refloat disabled</strong> covers the other pages in the same way while Refloat is disabled without the lock, for example
for the setup of a board. Refloat can be enabled again in VESC Tool.</li>
<li><strong>About</strong>: press five times on the version for <a href="/docs/charging/#extras-and-shipping-mode">Extras</a>. Press on the values
to scroll them.</li>
<li><strong>Games</strong> use stick and button themselves. To leave a game, press once, then press and hold for 0.4 seconds, until
it buzzes. Or tap <strong>Exit</strong>. Holding for one second still turns the remote off.</li>
</ul>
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
<td>What an item does with a key</td>
<td><code>slint/ui/navigation-focus.slint</code></td>
</tr>
<tr>
<td>What stick and button do on each page</td>
<td><code>crates/screens/src/ui/navigation.rs</code>, <code>crates/control/src/input_router.rs</code></td>
</tr>
<tr>
<td>Clicks and ticks</td>
<td><code>slint/ui/haptics.slint</code>, <code>crates/services/src/haptic.rs</code></td>
</tr>
<tr>
<td>Presses, double presses, holds</td>
<td><code>crates/core/src/button.rs</code>, <code>crates/control/src/remoteinputs.rs</code></td>
</tr>
</tbody>
</table></div>
<p>The <a href="/docs/simulator/#controls">simulator</a> has keys for all of this. The tests run the real pages:</p>
<pre><code class="language-sh">cd firmware
cargo test -p pm-ui
</code></pre>
`,headings:[{id:`the-basics`,title:`The basics`,level:2},{id:`more-buttons`,title:`More buttons`,level:2},{id:`what-you-feel-and-hear`,title:`What you feel and hear`,level:2},{id:`changing-a-value`,title:`Changing a value`,level:2},{id:`single-pages`,title:`Single pages`,level:2},{id:`in-the-code`,title:`In the code`,level:2}]};export{e as default};