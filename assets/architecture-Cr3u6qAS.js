var e={source:`docs/architecture.md`,route:`architecture`,title:`Architecture`,group:`For developers`,description:`How the firmware is divided, and what runs where.`,html:`<p>The firmware is a bare-metal Rust program for the ESP32-S3. It uses <code>esp-hal</code> for the chip,
<a href="https://embassy.dev" target="_blank" rel="noopener noreferrer">Embassy</a> for async tasks and <a href="/docs/slint/">Slint</a> for the screens. There is no FreeRTOS and no
ESP-IDF, except for the bootloader and Espressif's radio libraries.</p>
<p>This page says how the firmware is built up and where to add what. <a href="/docs/design-choices/">Design choices</a> says why.</p>
<ul>
<li><a href="#crates-and-layers">Crates and layers</a></li>
<li><a href="#executors-and-tasks">Executors and tasks</a></li>
<li><a href="#shared-state">Shared state</a></li>
<li><a href="#start">Start</a></li>
<li><a href="#from-the-stick-to-the-board">From the stick to the board</a></li>
<li><a href="#sharing-the-radio">Sharing the radio</a></li>
<li><a href="#display">Display</a></li>
<li><a href="#storage">Storage</a></li>
<li><a href="#power-and-sleep">Power and sleep</a></li>
<li><a href="#watchdogs-panics-and-the-log">Watchdogs, panics and the log</a></li>
<li><a href="#the-same-code-on-a-computer">The same code on a computer</a></li>
<li><a href="#where-to-add-what">Where to add what</a></li>
</ul>
<h2 id="crates-and-layers">Crates and layers</h2>
<p>Each layer is a crate in <code>firmware/crates</code>. A crate may only use the crates in the last column. Cargo enforces that, and
<code>firmware/tests/tools/check_boundaries.py</code> checks the table and the rules below.</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Crate</th>
<th>Folder</th>
<th>Its one job</th>
<th>May use</th>
</tr>
</thead>
<tbody>
<tr>
<td><code>pm-board</code></td>
<td><code>board</code></td>
<td>The constants of the board, read from <code>firmware/boards/&lt;board&gt;.toml</code></td>
<td>-</td>
</tr>
<tr>
<td><code>pm-core</code></td>
<td><code>core</code></td>
<td>Logic without hardware and without waiting: packets, stick curve, filters, estimates, decisions</td>
<td>board</td>
</tr>
<tr>
<td><code>pm-hal</code></td>
<td><code>hal</code></td>
<td>The chip: executors, time, pins, buses, radio driver, flash, NVS, core dumps, sleep. One version for the remote (<code>src/esp</code>), one for the computer (<code>src/host</code>)</td>
<td>board, core</td>
</tr>
<tr>
<td><code>pm-drivers</code></td>
<td><code>drivers</code></td>
<td>One module for each external chip: panels, touch, chargers, motion sensor, vibration</td>
<td>board, core, hal</td>
</tr>
<tr>
<td><code>pm-storage</code></td>
<td><code>storage</code></td>
<td>Formats in flash: LittleFS, installed games, update images</td>
<td>core, hal</td>
</tr>
<tr>
<td><code>pm-settings</code></td>
<td><code>settings</code></td>
<td>Settings and pairing data: types, defaults, migrations, saving, the JSON schema for the console</td>
<td>board, core, hal</td>
</tr>
<tr>
<td><code>pm-control</code></td>
<td><code>control</code></td>
<td>The control path: stick, button, transmitter, receiver, connection, pairing, ESP-NOW, Bluetooth, telemetry</td>
<td>board, core, hal, settings</td>
</tr>
<tr>
<td><code>pm-net</code></td>
<td><code>net</code></td>
<td>Wi-Fi station, IP, TLS, update download</td>
<td>board, core, hal, storage</td>
</tr>
<tr>
<td><code>pm-services</code></td>
<td><code>services</code></td>
<td>Power, charging, auto-off, LED, buzzer, vibration, motion sensor, console, diagnostics, sharing the radio</td>
<td>board, core, hal, drivers, storage, settings, control, net</td>
</tr>
<tr>
<td><code>pm-lua</code></td>
<td><code>lua</code></td>
<td>The Lua interpreter</td>
<td>core, hal</td>
</tr>
<tr>
<td><code>pm-ui</code></td>
<td><code>ui</code></td>
<td>The Rust code that Slint makes from <code>firmware/slint</code></td>
<td>board</td>
</tr>
<tr>
<td><code>pm-screens</code></td>
<td><code>screens</code></td>
<td>Drawing, event loop, navigation, all screens, games</td>
<td>board, core, hal, drivers, settings, control, net, services, lua, ui</td>
</tr>
<tr>
<td><code>pm-app</code></td>
<td><code>app</code></td>
<td>Start order, list of tasks, connections between the layers, self-test</td>
<td>board, core, hal, storage, settings, control, net, services, screens, ui</td>
</tr>
<tr>
<td><code>pubmote</code></td>
<td><code>firmware</code></td>
<td>The program for the remote. A workspace of its own, because it is built for another processor</td>
<td>app, hal</td>
</tr>
</tbody>
</table></div>
<p><code>firmware/simulator</code> holds the programs for the computer. They are workspaces of their own too.</p>
<p>Rules:</p>
<ol>
<li><strong>A lower layer never calls a higher one.</strong> It publishes state, or has a place for a function that <code>pm-app</code> fills in.</li>
<li><strong>Each piece of state has one owner.</strong> Others read a copy or send a command.</li>
<li><strong>Decide first, then act.</strong> A decision is a plain function in <code>pm-core</code>: state, input and time go in, the new
state and the actions come out. The async task around it stays thin. So decisions can be tested without hardware.</li>
<li>No memory allocation for each packet, stick reading or frame.</li>
<li>Errors are <code>Result</code> values. Bad input never restarts the remote.</li>
</ol>
<p><code>check_boundaries.py</code> also checks these:</p>
<ul>
<li>Slint is only used in <code>pm-ui</code>, <code>pm-screens</code> and the self-test. Chip crates (<code>esp-*</code>) only in <code>pm-hal</code> and the program.</li>
<li><code>pm-core</code> does not use Embassy. It has no clock: time is an argument.</li>
<li>Tasks are only started in <code>app/src/tasks.rs</code> and <code>app/src/boot.rs</code>. Only <code>pm_hal::exec</code> makes threads. The one
exception is the TLS thread of an update.</li>
<li>The control path waits with <code>pm_hal::time</code>, which counts whole ticks, not with <code>embassy_time</code>.</li>
<li>No <code>Arc</code> and no atomics on the heap, because the heap can be in PSRAM.</li>
<li>The two radio links (<code>espnow.rs</code>, <code>comms_ble.rs</code>) only carry bytes. They know no packets and no telemetry.</li>
<li>Settings, telemetry and the connection state have no public statics.</li>
<li>Each source file belongs to a crate through a <code>mod</code> line.</li>
</ul>
<h3 id="hooks-upwards">Hooks upwards</h3>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Hook</th>
<th>Filled in</th>
<th>Goes to</th>
</tr>
</thead>
<tbody>
<tr>
<td><code>pm_control::events::ControlEvents</code></td>
<td><code>boot.rs</code>, <code>connect_layers</code></td>
<td>auto-off timer, pairing screen, connection alerts, settings page</td>
</tr>
<tr>
<td><code>power_management_set_display_off</code></td>
<td><code>boot.rs</code>, <code>connect_layers</code></td>
<td>the display, before deep sleep</td>
</tr>
<tr>
<td><code>ButtonHooks</code></td>
<td><code>tasks.rs</code></td>
<td>auto-off timer, vibration, the UI</td>
</tr>
<tr>
<td><code>ConsoleHooks</code></td>
<td><code>tasks.rs</code></td>
<td>splash screen, frame counter, further commands</td>
</tr>
</tbody>
</table></div>
<h2 id="executors-and-tasks">Executors and tasks</h2>
<p>An async task has no stack of its own. It gives up the processor at each <code>.await</code>. An <em>executor</em> runs many tasks on one
thread, one after the other. The threads belong to <code>esp-rtos</code>, the small scheduler that the radio libraries need anyway.
A higher number is a higher priority.</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Executor</th>
<th>Core</th>
<th>Priority</th>
<th>Stack</th>
<th>Longest step</th>
<th>What runs there</th>
</tr>
</thead>
<tbody>
<tr>
<td><code>Bluetooth</code></td>
<td>0</td>
<td>21</td>
<td>10 KB</td>
<td>-</td>
<td>The Bluetooth host. Starts when Bluetooth is first used</td>
</tr>
<tr>
<td><code>Control</code></td>
<td>0</td>
<td>20</td>
<td>6 KB</td>
<td>500 us</td>
<td>Stick, transmitter, receiver, connection</td>
</tr>
<tr>
<td><code>System</code></td>
<td>0</td>
<td>5</td>
<td>12 KB</td>
<td>5 ms</td>
<td>All other small tasks</td>
</tr>
<tr>
<td><code>Worker</code></td>
<td>0</td>
<td>2</td>
<td>10 KB</td>
<td>-</td>
<td>Work that blocks: flash writes, starting the radio</td>
</tr>
<tr>
<td><code>Ui</code></td>
<td>1</td>
<td>20</td>
<td>32 KB</td>
<td>a frame</td>
<td>Slint, all screens, the games</td>
</tr>
<tr>
<td><code>Display</code></td>
<td>1</td>
<td>21</td>
<td>6 KB</td>
<td>a frame</td>
<td>Sends whole frames. Only starts on boards with <code>framebuffer = true</code></td>
</tr>
</tbody>
</table></div>
<p>A step is the time between two <code>.await</code>. A task on <code>Control</code> or <code>System</code> never blocks: no flash write, no busy loop,
no long calculation. <code>exec::on_worker(..)</code> runs such work on <code>Worker</code> and waits for the result. A <code>Worker</code> job must
not wait for another <code>Worker</code> job. Work with a large stack gets a thread of its own for the time it runs
(<code>exec::run_blocking</code>, priority 1). Today that is only the TLS part of an update.</p>
<p>Nearly all tasks are permanent. Those that only run at times wait for a start signal. <code>app/src/tasks.rs</code> lists them:</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Executor</th>
<th>Task</th>
<th>When it runs</th>
</tr>
</thead>
<tbody>
<tr>
<td><code>Control</code></td>
<td><code>thumbstick_task</code></td>
<td>every 10 ms</td>
</tr>
<tr>
<td><code>Control</code></td>
<td><code>transmitter_task</code></td>
<td>every 20 ms</td>
</tr>
<tr>
<td><code>Control</code></td>
<td><code>receiver_task</code></td>
<td>on a packet</td>
</tr>
<tr>
<td><code>Control</code></td>
<td><code>connection_task</code></td>
<td>every 20 ms</td>
</tr>
<tr>
<td><code>Control</code></td>
<td><code>stick_navigation_task</code></td>
<td>every 30 ms: moves the focus on the screen</td>
</tr>
<tr>
<td><code>System</code></td>
<td><code>power_management_task</code></td>
<td>every 100 ms and on a request; battery and charger every second</td>
</tr>
<tr>
<td><code>System</code></td>
<td><code>buttons_task</code></td>
<td>every 5 ms</td>
</tr>
<tr>
<td><code>System</code></td>
<td><code>imu_task</code></td>
<td>every 50 ms</td>
</tr>
<tr>
<td><code>System</code></td>
<td><code>vehicle_monitor_task</code></td>
<td>every 100 ms and when the connection changes: duty cycle warning, connection alerts</td>
</tr>
<tr>
<td><code>System</code></td>
<td><code>led_task</code>, <code>buzzer_task</code>, <code>haptic_task</code></td>
<td>while there is something to show or play</td>
</tr>
<tr>
<td><code>System</code></td>
<td><code>panel_task</code></td>
<td>starts the panel, then reads the touch controller</td>
</tr>
<tr>
<td><code>System</code></td>
<td><code>sleep_timer_task</code>, <code>restart_task</code>, <code>log::writer</code>, <code>console_task</code></td>
<td>on an event</td>
</tr>
<tr>
<td><code>System</code></td>
<td><code>radio_session_task</code>, <code>update_screen_task</code>, <code>wifi_screen_task</code></td>
<td>on a request</td>
</tr>
<tr>
<td><code>System</code></td>
<td><code>wifi_task</code>, <code>net_driver_task</code>, <code>net_task</code></td>
<td>while Wi-Fi is on</td>
</tr>
<tr>
<td><code>Worker</code></td>
<td><code>settings_save_task</code></td>
<td>when pairing data has changed</td>
</tr>
<tr>
<td><code>Ui</code></td>
<td><code>ui_task</code></td>
<td>on an event, a touch or for a frame</td>
</tr>
<tr>
<td><code>Display</code></td>
<td><code>present_task</code></td>
<td>for a frame, with a framebuffer</td>
</tr>
</tbody>
</table></div>
<p>For tests there are also <code>test_mode_task</code>, <code>mem_debug_task</code> and <code>selftest_task</code>.</p>
<p>To stop a task of the board link, <code>control/src/service.rs</code> sets a flag and waits up to 1 s for the end of its loop. The
task itself stays and can start again.</p>
<h2 id="shared-state">Shared state</h2>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>State</th>
<th>Owner</th>
<th>How others use it</th>
</tr>
</thead>
<tbody>
<tr>
<td>Settings, calibration, pins, paired boards</td>
<td><code>settings/src/state.rs</code></td>
<td><code>settings_get_*</code> copies one record, <code>settings_snapshot</code> all of them</td>
</tr>
<tr>
<td>Telemetry, battery</td>
<td><code>control/src/stats.rs</code></td>
<td><code>stats_snapshot</code> copies it. <code>stats_register_update_cb</code> reports changes</td>
</tr>
<tr>
<td>Connection and pairing state</td>
<td><code>control/src/connection.rs</code>, <code>pairing.rs</code></td>
<td>functions to read; two reads are no common snapshot</td>
</tr>
<tr>
<td>Stick position</td>
<td><code>control/src/remoteinputs.rs</code>, <code>input_router.rs</code></td>
<td>a copy. The router decides whether the stick belongs to the board, the menu or a game</td>
</tr>
<tr>
<td>Panel</td>
<td>the UI loop in <code>screens/src/display/ui_loop.rs</code>, or <code>present_task</code> with a framebuffer</td>
<td>brightness, rotation and sleep are requests that it handles between two frames</td>
</tr>
<tr>
<td>Slint window</td>
<td>the <code>Ui</code> executor</td>
<td>other tasks use <code>invoke_from_event_loop</code></td>
</tr>
<tr>
<td>Charger, motion sensor, vibration chip</td>
<td>one service each, behind an async mutex</td>
<td>copies of the last reading</td>
</tr>
<tr>
<td>What the user feels</td>
<td><code>services/src/haptic.rs</code></td>
<td><code>haptic_alert</code> for riding and connection alerts, <code>haptic_vibrate</code>, <code>haptic_tap</code> for a click, <code>haptic_tick</code> for a step of the stick. The first one wins and ignores the setting <strong>UI haptics</strong>, which is only checked there</td>
</tr>
<tr>
<td>Connection alerts</td>
<td><code>services/src/connection_alerts.rs</code>, run by <code>vehicle_monitor_task</code></td>
<td>They wait for a riding alert to end, and up to 1 s for another sound, then tell the state of that moment, at most one in 1.5 s. If the other sound goes on, they only vibrate</td>
</tr>
<tr>
<td>Lock of the board</td>
<td><code>control/src/lock.rs</code>, with the decisions in <code>core/src/control/lock.rs</code></td>
<td>The page that covers all others asks it every 0.2 s what to show, and <code>services/src/board_alarm.rs</code> when to ring</td>
</tr>
<tr>
<td>Flash</td>
<td>the caller, on <code>Worker</code></td>
<td><code>exec::on_worker</code></td>
</tr>
</tbody>
</table></div>
<p>Three kinds of locks:</p>
<ul>
<li><code>pm_hal::sync::Critical</code>: interrupts off for a few instructions, to copy a small value.</li>
<li><code>pm_hal::sync::Mutex</code>: a lock with priority inheritance. Hold it for microseconds, never across an <code>.await</code>.</li>
<li><code>embassy_sync</code> mutex: for a device that is used across an <code>.await</code>.</li>
</ul>
<p>Between tasks: <code>Signal</code> for the newest value, <code>Channel</code> for a queue. A full queue never blocks the sender.</p>
<h2 id="start">Start</h2>
<p>The ROM starts the bootloader, and the bootloader starts the selected app slot. Then:</p>
<ol>
<li><code>hal/src/esp/boot.rs</code>: clocks, a watchdog of 9 s, PSRAM with its tuning, the copy of the code to PSRAM, heap,
scheduler, second core, check of the last core dump. Then it starts the thread <code>main</code>.</li>
<li><code>app_main</code> in <code>app/src/boot.rs</code> runs on that thread. It may block. It
<ol>
<li>connects the layers, releases the pins held in sleep, and switches on the power of the sensors</li>
<li>loads the settings</li>
<li>starts <code>System</code>, <code>Control</code> and <code>Worker</code></li>
<li>checks why the remote woke. After a wake that was not meant it sleeps again here, before the charger starts</li>
<li>starts ADC, buzzer, LED and power management</li>
<li>starts panel and vibration; from here the start counts as wanted, with sound and vibration</li>
<li>starts the stick and mounts the game storage</li>
<li>starts the UI and the motion sensor at the same time, and waits for the first frame</li>
<li>starts the radio and connects to the board</li>
<li>starts the console and logs <code>Boot complete</code></li>
</ol>
</li>
</ol>
<p>The thread <code>main</code> ends there.</p>
<h2 id="from-the-stick-to-the-board">From the stick to the board</h2>
<pre><code class="language-text">ADC -&gt; thumbstick_task -&gt; stick position -&gt; transmitter_task -&gt; ESP-NOW or Bluetooth -&gt; board
       10 ms              one copy          20 ms

board -&gt; ESP-NOW or Bluetooth -&gt; queue (10) -&gt; receiver_task -&gt; telemetry -&gt; connection_task, screens
</code></pre>
<ul>
<li><strong>Stick</strong>: <code>thumbstick_task</code> reads the ADC, and <code>core/src/stick</code> applies calibration, dead zone, expo and inversion. A
failed reading keeps the last value for 200 ms, then the stick is neutral (<code>core/src/stick_guard.rs</code>).
<code>transmitter_task</code> also reads it right before each packet, so the position in a packet is never an old one.</li>
<li><strong>Router</strong>: while a menu or a game uses the stick, the board gets neutral.</li>
<li><strong>Transmitter</strong>: <code>core/src/control/transmitter.rs</code> decides what is due, <code>control/src/transmitter.rs</code> sends it.
<ul>
<li>ESP-NOW: a packet every 20 ms. If nothing changed and the link is up, one every 100 ms. A failed send is tried again
after 5 ms.</li>
<li>Bluetooth: at least 20 ms between packets, and one every 100 ms if nothing changed. After a failed write it pauses
100 ms. At most six writes wait, so the board gets only a few old stick positions after a stall.</li>
<li>Requests about the lock, the lights and the BMS of the board go out only when no stick packet is due and the stick
has not moved, one at a time. The Stats page asks for each once a second, at most five times. Without an answer it
stops until the next connection. After an answer it asks every 5 s, and the pages <strong>Board lights</strong> and <strong>BMS</strong>
every second for their own values. The lock is asked for on any page, every second while the board is locked.
<code>core/src/control/reads.rs</code>, <code>lock.rs</code>, <code>lights.rs</code> and <code>bms.rs</code> decide this.</li>
<li>One packet has room for 24 cells of the BMS, so 50 cells take three. The remote asks for them 0.1 s apart, and only
while the page <strong>BMS</strong> is open.</li>
</ul>
</li>
<li><strong>Receiver</strong>: checks the secret code, updates the telemetry, answers pairing. While it looks for a board over
ESP-NOW, it changes the channel every 200 ms, but stays on the saved channel for the first 3 s after a loss.</li>
<li><strong>Connection</strong>: without data for 1 s the state is &quot;reconnecting&quot;, after 30 s the remote gives up.</li>
</ul>
<p>Both links implement <code>CommsDriver</code> in <code>control/src/comms.rs</code>. Packet formats are in <code>core/src/protocol.rs</code>. The
board side is <a href="https://github.com/techfoundrynz/express_accessories/tree/main/lib_pubmote" target="_blank" rel="noopener noreferrer"><code>lib_pubmote</code></a>.</p>
<h2 id="sharing-the-radio">Sharing the radio</h2>
<p>The board link and Wi-Fi cannot run at the same time. <code>services/src/radio_session.rs</code> is the only task that hands
the radio over, one request after the other:</p>
<ol>
<li>Stop connection, transmitter and receiver.</li>
<li>Stop Bluetooth, or keep the Wi-Fi driver of ESP-NOW but stop using it.</li>
<li>Start Wi-Fi as a station, for a scan or an update.</li>
<li>Afterwards: stop Wi-Fi, start the old link, connect again if it was connected before.</li>
</ol>
<p>A hand-over that fails half-way can be repeated. Other work that must not meet a hand-over, such as replacing the
paired boards, goes through the same queue.</p>
<p><a href="/docs/ota/">OTA updates</a> describes the update itself.</p>
<h2 id="display">Display</h2>
<p><code>ui_task</code> runs the Slint event loop. The renderer draws line by line into small buffers in internal RAM, and DMA
sends them to the panel. There is no frame buffer. <a href="/docs/render-performance/">Rendering performance</a> explains it.</p>
<ul>
<li><code>screens/src/display</code>: event loop, drawing, touch, brightness.</li>
<li><code>screens/src/screens</code>: one file for each page. It fills the page with values and handles its callbacks.</li>
<li><code>screens/src/ui/navigation.rs</code>: which page is open, and what happens on entering and leaving it.</li>
<li><code>firmware/slint/ui</code>: the look of the pages.</li>
</ul>
<p>A Slint callback must not wait. It changes state or sends a command, and the answer comes back through
<code>invoke_from_event_loop</code>.</p>
<h2 id="storage">Storage</h2>
<p>Partitions, from <code>firmware/partitions.csv</code>:</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Name</th>
<th>Offset</th>
<th>Size</th>
<th>Content</th>
</tr>
</thead>
<tbody>
<tr>
<td><code>nvs</code></td>
<td>0x9000</td>
<td>20 KB</td>
<td>settings, paired boards, calibration, radio calibration</td>
</tr>
<tr>
<td><code>otadata</code></td>
<td>0xE000</td>
<td>8 KB</td>
<td>which app slot starts</td>
</tr>
<tr>
<td><code>app0</code>, <code>app1</code></td>
<td>0x10000, 0x700000</td>
<td>6.9 MB each</td>
<td>the firmware. An update writes the slot that is not running</td>
</tr>
<tr>
<td><code>littlefs</code></td>
<td>0xDF0000</td>
<td>2 MB</td>
<td>games</td>
</tr>
<tr>
<td><code>coredump</code></td>
<td>0xFF0000</td>
<td>64 KB</td>
<td>registers and stacks of the last crash</td>
</tr>
</tbody>
</table></div>
<ul>
<li><code>hal/src/flash.rs</code> finds partitions and app slots. <code>hal/src/nvs_flash</code> is our own NVS in the format of ESP-IDF,
<code>storage/src/littlefs</code> our own LittleFS.</li>
<li><strong>A flash write stops both cores</strong>, usually for about 45 ms when a sector is erased. So saves are rare, small, and
run on <code>Worker</code>.</li>
<li>Pairing data is saved in the background. <code>settings_flush().await</code> waits for that, and must come before a restart,
sleep or an erase.</li>
</ul>
<p>The memory for the program:</p>
<ul>
<li>Internal RAM holds stacks, DMA buffers, small blocks and everything with a lock. PSRAM holds blocks above 512 bytes,
pictures, games and, if the board has enough of it, a copy of the program code.</li>
<li>32 KB of internal RAM is kept back for DMA and for the radio.</li>
</ul>
<h2 id="power-and-sleep">Power and sleep</h2>
<p><code>services/src/powermanagement.rs</code> owns the battery, the charger and every way to turn the remote off. &quot;Off&quot; is deep
sleep.</p>
<ul>
<li>The way into sleep is one function, <code>enter_sleep_internal</code>: stop the link, display off, wait for the release of the
button, save, stop the chips one after the other, power off the sensors, set the wake pins, sleep.</li>
<li>The button and the interrupt pin of the charger wake the chip. A small program for the low-power coprocessor (ULP)
then watches the button while the chip starts. Only a hold of 500 ms counts, anything shorter goes back to sleep.</li>
<li><code>core/src/wake.rs</code> decides why the remote woke, <code>core/src/battery.rs</code> when the battery is empty.</li>
<li>Holding the button for 10 s turns the remote off, also if the UI hangs. Only a ride with live telemetry puts it off.</li>
</ul>
<p><a href="/docs/charging/">Charging</a> has the details about chargers, wake and shipping mode.</p>
<h2 id="watchdogs-panics-and-the-log">Watchdogs, panics and the log</h2>
<ul>
<li><strong>Task watchdog, 5 s</strong>: each executor and the important tasks have an entry. A hanging one restarts the remote.</li>
<li><strong>Interrupt watchdog</strong>: interrupts blocked for 300 ms give a warning, the second time in a row a panic. After 3 s the
hardware restarts the remote.</li>
<li><strong>A panic</strong> prints file, line and a backtrace, writes a core dump and restarts. The dump has registers and stacks,
no heap. Of several crashes in a row during the start, only the first is kept.</li>
<li><strong>The log</strong> goes to a buffer, and a task writes it out. If the computer is too slow, lines are dropped and
counted. The log never holds up a task.</li>
</ul>
<p><a href="/docs/development/">Development</a> says how to read the log, a backtrace and a core dump.</p>
<h2 id="the-same-code-on-a-computer">The same code on a computer</h2>
<p><code>pm-hal</code> has a second version in <code>hal/src/host</code>. With it, all crates above run on the computer without changes.</p>
<ul>
<li><strong>Tests</strong> are in the folder <code>tests</code> of each crate. <code>pm_hal::fake</code> gives a test the chip: <code>fake::start()</code> resets
it, then the test sets pins, ADC values or I2C answers, and reads packets, flash or the picture on the panel. All
tasks run on one thread, and the clock only moves when the test says so. A test of a 30 s timeout takes no time.</li>
<li><strong>The simulator</strong> starts <code>app_main</code> with the real clock, and adds models of the chips, of a board and of Wi-Fi
networks. See <a href="/docs/simulator/">Simulator</a>.</li>
</ul>
<p>Neither shows real timing, stack use or radio behaviour. That needs a remote: <a href="/docs/hardware-tests/">Hardware tests</a>.</p>
<h2 id="where-to-add-what">Where to add what</h2>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>You want to add</th>
<th>Do this</th>
</tr>
</thead>
<tbody>
<tr>
<td>A board</td>
<td>A file in <code>firmware/boards</code>, see <a href="/docs/adding-a-board/">Adding a board</a></td>
</tr>
<tr>
<td>A driver for a chip</td>
<td>A module in <code>pm-drivers</code> over the <code>embedded-hal</code> traits, and its choice in the service that uses it</td>
</tr>
<tr>
<td>A setting</td>
<td>Field and default in <code>settings/src/types.rs</code>, reading and saving in <code>records.rs</code>, and an entry in <code>schema.rs</code> for the web tool. See <a href="/docs/settings-console/">Settings console</a></td>
</tr>
<tr>
<td>A page</td>
<td>A <code>.slint</code> file in <code>firmware/slint/ui</code>, a file in <code>screens/src/screens</code>, and an entry in <code>screens/src/ui/navigation.rs</code>. See <a href="/docs/slint/">Slint</a></td>
</tr>
<tr>
<td>A packet or command to the board</td>
<td>The format in <code>core/src/protocol.rs</code>, sending in <code>control/src/commands.rs</code>, receiving in <code>receiver.rs</code>, and the board side in <a href="https://github.com/techfoundrynz/express_accessories/tree/main/lib_pubmote" target="_blank" rel="noopener noreferrer"><code>lib_pubmote</code></a></td>
</tr>
<tr>
<td>A console command</td>
<td><code>services/src/console.rs</code>. If it needs a higher crate, pass it in with <code>ConsoleHooks</code></td>
</tr>
<tr>
<td>A background task</td>
<td>The <code>async fn</code> in the crate it belongs to, and its start in <code>app/src/tasks.rs</code></td>
</tr>
<tr>
<td>A function for games</td>
<td><code>screens/src/screens/game_api.rs</code>, see <a href="/docs/games/">Installable games</a></td>
</tr>
<tr>
<td>Logic with a decision in it</td>
<td>A function in <code>pm-core</code> with tests</td>
</tr>
</tbody>
</table></div>
`,headings:[{id:`crates-and-layers`,title:`Crates and layers`,level:2},{id:`hooks-upwards`,title:`Hooks upwards`,level:3},{id:`executors-and-tasks`,title:`Executors and tasks`,level:2},{id:`shared-state`,title:`Shared state`,level:2},{id:`start`,title:`Start`,level:2},{id:`from-the-stick-to-the-board`,title:`From the stick to the board`,level:2},{id:`sharing-the-radio`,title:`Sharing the radio`,level:2},{id:`display`,title:`Display`,level:2},{id:`storage`,title:`Storage`,level:2},{id:`power-and-sleep`,title:`Power and sleep`,level:2},{id:`watchdogs-panics-and-the-log`,title:`Watchdogs, panics and the log`,level:2},{id:`the-same-code-on-a-computer`,title:`The same code on a computer`,level:2},{id:`where-to-add-what`,title:`Where to add what`,level:2}]};export{e as default};