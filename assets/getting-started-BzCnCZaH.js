const e={source:"docs/quick-start.md",route:"getting-started",title:"Getting started",group:"Start here",description:"Install the firmware, calibrate the stick and pair your board.",html:`<p>From a new remote to the first ride: install the firmware, calibrate the stick, and pair the remote with your board.</p>
<p>You need:</p>
<ul>
<li>A Pubmote remote. If you still have to build it, see the <a href="/docs/builds/leaf-blaster/">Leaf Blaster</a>, the
<a href="/docs/builds/snowmote-2/">Snowmote 2</a>, or the <a href="https://github.com/techfoundrynz/Pubmote/blob/master/README.md#hardware-prerequisites" target="_blank" rel="noopener noreferrer">parts</a></li>
<li>A board with a VESC and a VESC Express, both with firmware 6.05 or newer</li>
<li>VESC Tool</li>
<li>A USB cable that also carries data, and Chrome or Edge on a computer</li>
</ul>
<h2 id="install-the-firmware">Install the firmware</h2>
<ol>
<li>Connect the remote to your computer.</li>
<li>Open <a href="https://pubmote.com/" target="_blank" rel="noopener noreferrer">pubmote.com</a> and press <strong>Connect</strong>. Choose the port of the remote.</li>
<li>Choose the firmware for your remote and press the button to flash it. Leave the cable in until it is done.
For the Leaf Blaster and the Snowmote 2, choose <strong>Leafblaster</strong>. There are two, one for each display they come with: if
the screen stays dark or the picture is shifted, take the other.</li>
</ol>
<p>The remote then restarts and welcomes you with a QR code that leads to this page. <strong>Calibrate</strong> starts the next step.
<strong>Later</strong> closes it until the next start. You find the code again on the second page of <strong>Menu &gt; About</strong>.</p>
<h2 id="calibrate-the-stick">Calibrate the stick</h2>
<p>To do it again later, swipe down on the main screen to open the menu, and tap <strong>Settings</strong>, <strong>Inputs</strong> and
<strong>Calibrate stick</strong>. It has four steps, and <strong>Next</strong> goes to the following one:</p>
<ol>
<li><strong>Center</strong>: let go of the stick, and wait for the green ring.</li>
<li><strong>Range</strong>: push the stick as far as it goes, in all directions. Each arrow turns green once its side is found.</li>
<li><strong>Deadzone</strong>: push the stick and let go, a few times. The remote ignores movements as small as the blue part.</li>
<li><strong>Test</strong>: the picture shows what your board will get. Up must go up. Then tap <strong>Save</strong>.</li>
</ol>
<p>If up and down are the wrong way round, turn on <strong>Invert stick</strong> on the Inputs page. <strong>Stick curve</strong> makes the stick finer
around the center.</p>
<p><img src="/docs/images/remote-calibration.webp" alt="The steps of the calibration on the remote" loading="lazy"></p>
<h2 id="change-the-settings">Change the settings</h2>
<p><strong>Menu &gt; Display</strong> has everything about the screen, and <strong>Menu &gt; Settings</strong> the rest. An arrow behind a line opens a page
or a list. All other lines change with each tap. Changes apply at once, and the remote saves them.</p>
<p><img src="/docs/images/remote-settings.webp" alt="The settings on the remote" loading="lazy"></p>
<h2 id="prepare-the-board">Prepare the board</h2>
<ol>
<li>Install Float Accessories on your VESC Express. <a href="https://pubmote.com/" target="_blank" rel="noopener noreferrer">pubmote.com</a> has the package and the steps, under
<strong>Float Accessories</strong>.</li>
<li>In VESC Tool, open <strong>VESC Express &gt; WiFi</strong>, set <strong>WiFi Mode</strong> to <strong>Access Point</strong> and press <strong>Write</strong>. The remote can
also connect over Bluetooth. For this, open <strong>VESC Express &gt; Bluetooth</strong>, set <strong>Bluetooth Mode</strong> to <strong>Enabled</strong> and
press <strong>Write</strong>.</li>
<li>Open Float Accessories in VESC Tool, under <strong>App UI</strong>. In <strong>Settings</strong>, turn on <strong>Pubmote Remote</strong> and press
<strong>Save Config</strong>.</li>
</ol>
<p><img src="/docs/images/vesc-express-wifi.webp" alt="WiFi Mode in VESC Tool" loading="lazy"></p>
<p><img src="/docs/images/vesc-express-bluetooth.webp" alt="Bluetooth Mode in VESC Tool" loading="lazy"></p>
<p><img src="/docs/images/float-accessories-settings.webp" alt="Pubmote Remote and Save Config in Float Accessories" loading="lazy"></p>
<h2 id="pair-the-remote">Pair the remote</h2>
<ol>
<li>On the remote, open <strong>Menu &gt; Boards</strong> and tap <strong>Pair New</strong>.</li>
<li>Choose <strong>ESP-NOW</strong>. It is faster than Bluetooth. If you choose <strong>BLE</strong>, tap your board in the list.</li>
<li>In Float Accessories, open <strong>Configure</strong> and press <strong>Pair Pubmote</strong>.</li>
<li>Compare the code on the remote with the one in VESC Tool. If they are the same, press <strong>Accept</strong>.</li>
</ol>
<p><img src="/docs/images/remote-pairing.webp" alt="Pairing on the remote" loading="lazy"></p>
<p><img src="/docs/images/float-accessories-pairing.webp" alt="Pair Pubmote and the code in Float Accessories" loading="lazy"></p>
<p>The remote now shows the battery of the board, and connects by itself the next time. It can store more than one board:
tap one in <strong>Menu &gt; Boards</strong> and then <strong>Connect</strong>.</p>
<h2 id="allow-the-board-to-use-the-stick">Allow the board to use the stick</h2>
<p>For Refloat, connect VESC Tool to the VESC, not to the VESC Express. Open <strong>Refloat Cfg &gt; Remote</strong>:</p>
<ul>
<li><strong>Remote Type</strong>: UART</li>
<li><strong>Tiltback Angle Limit</strong>: how far the stick can tilt the board. At 0 it does nothing</li>
<li><strong>Smoothing Time Constant</strong>: how softly the board follows the stick. Older versions have <strong>Tiltback Speed</strong>, which must
be more than 0</li>
<li><strong>Invert Throttle</strong>: which way the board tilts</li>
<li><strong>Input Deadband</strong>: at least 1 %, and far below 100 %</li>
<li><strong>Maximum Move Speed</strong>: 0, unless you want to drive the motor with the remote. In older versions this is
<strong>Throttle Current Maximum</strong></li>
</ul>
<p>Then press <strong>Write</strong>.</p>
<p><img src="/docs/images/refloat-remote.webp" alt="The settings for the remote in Refloat" loading="lazy"></p>
<p>Hold the board and move the stick before you ride: the board must tilt the way you want, and return when you let go.</p>
<h2 id="what-it-is-good-for">What it is good for</h2>
<p>On the main screen, the stick tilts the board. Riders use it for:</p>
<ul>
<li>Hills: nose up on the way up, nose down on the way down</li>
<li>Hard acceleration and braking</li>
<li>Headwind: nose down, so that you lean less</li>
<li>Drops, bonks, nose slides, tail drags and climbing over things</li>
<li>Finding your balance again</li>
<li>Bucking friends off your board</li>
</ul>
<h2 id="if-something-does-not-work">If something does not work</h2>
<h3 id="the-remote-does-not-connect-or-loses-the-board">The remote does not connect, or loses the board</h3>
<ul>
<li>Is the right board selected in <strong>Menu &gt; Boards</strong>?</li>
<li>For ESP-NOW, <strong>WiFi Mode</strong> of the VESC Express must be <strong>Access Point</strong>. <strong>Station</strong> makes it search other channels.</li>
</ul>
<h3 id="the-remote-shows-no-pairing-code">The remote shows no pairing code</h3>
<ul>
<li>The VESC and the VESC Express need firmware 6.05 or newer.</li>
<li><strong>Pubmote Remote</strong> must be on in Float Accessories, and saved.</li>
<li>See if Float Accessories stopped with an error: VESC Tool shows it under <strong>LispBM Scripting</strong>.</li>
</ul>
<h3 id="it-is-connected-but-the-board-does-not-tilt">It is connected, but the board does not tilt</h3>
<ul>
<li>Check the <a href="#allow-the-board-to-use-the-stick">settings of Refloat</a>.</li>
<li>The VESC and the VESC Express need the same firmware version, and a working CAN connection.</li>
</ul>
<h3 id="the-board-tilts-the-wrong-way">The board tilts the wrong way</h3>
<p>Change <strong>Invert Throttle</strong> in Refloat, or <strong>Menu &gt; Settings &gt; Inputs &gt; Invert stick</strong> on the remote.</p>
<h3 id="the-battery-of-the-board-always-shows-0">The battery of the board always shows 0 %</h3>
<p>Refloat before version 1.1 and all versions of the Float package do not send it. Update to Refloat 1.1 or newer.</p>
<h3 id="something-else">Something else</h3>
<p><a href="https://github.com/techfoundrynz/Pubmote/issues" target="_blank" rel="noopener noreferrer">Open an issue</a> with your remote, its version from <strong>Menu &gt; About</strong>, and
the step that does not work.</p>
`,headings:[{id:"install-the-firmware",title:"Install the firmware",level:2},{id:"calibrate-the-stick",title:"Calibrate the stick",level:2},{id:"change-the-settings",title:"Change the settings",level:2},{id:"prepare-the-board",title:"Prepare the board",level:2},{id:"pair-the-remote",title:"Pair the remote",level:2},{id:"allow-the-board-to-use-the-stick",title:"Allow the board to use the stick",level:2},{id:"what-it-is-good-for",title:"What it is good for",level:2},{id:"if-something-does-not-work",title:"If something does not work",level:2},{id:"the-remote-does-not-connect-or-loses-the-board",title:"The remote does not connect, or loses the board",level:3},{id:"the-remote-shows-no-pairing-code",title:"The remote shows no pairing code",level:3},{id:"it-is-connected-but-the-board-does-not-tilt",title:"It is connected, but the board does not tilt",level:3},{id:"the-board-tilts-the-wrong-way",title:"The board tilts the wrong way",level:3},{id:"the-battery-of-the-board-always-shows-0",title:"The battery of the board always shows 0 %",level:3},{id:"something-else",title:"Something else",level:3}]};export{e as default};
