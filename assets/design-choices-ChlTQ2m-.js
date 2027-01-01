var e={source:`docs/design-choices.md`,route:`design-choices`,title:`Design choices`,group:`For developers`,description:`Why it is made like this, and what was tried.`,html:`<p>Why the firmware is made the way it is. <a href="/docs/architecture/">Architecture</a> says how it is built up. Numbers were
measured with version 0.13.0 on a Pingumote, unless a line says otherwise.</p>
<ul>
<li><a href="#platform">Platform</a></li>
<li><a href="#tasks-and-layers">Tasks and layers</a></li>
<li><a href="#memory">Memory</a></li>
<li><a href="#start-and-psram">Start and PSRAM</a></li>
<li><a href="#control-path-and-radio">Control path and radio</a></li>
<li><a href="#storage">Storage</a></li>
<li><a href="#wi-fi-and-updates">Wi-Fi and updates</a></li>
<li><a href="#bootloader">Bootloader</a></li>
<li><a href="#display">Display</a></li>
<li><a href="#games">Games</a></li>
<li><a href="#power">Power</a></li>
<li><a href="#console-log-and-crash-reports">Console, log and crash reports</a></li>
<li><a href="#tests">Tests</a></li>
<li><a href="#optimisations-and-what-they-gave">Optimisations and what they gave</a></li>
<li><a href="#differences-to-firmware-012">Differences to firmware 0.12</a></li>
</ul>
<h2 id="platform">Platform</h2>
<p><strong>Bare-metal <code>esp-hal</code>, not Rust on top of ESP-IDF (<code>esp-idf-svc</code>).</strong></p>
<ul>
<li>Espressif pays developers for <code>esp-hal</code>. The <code>esp-idf-*</code> crates are a community effort, and support new versions of
ESP-IDF late.</li>
<li>With ESP-IDF, most of the firmware would stay C: FreeRTOS, drivers, NVS, TLS, Bluetooth.</li>
<li>The build needs Cargo and Espressif's Rust toolchain, nothing else. No CMake, no component manager.</li>
<li>The Slint fork runs without <code>std</code>.</li>
</ul>
<p>What we pay for it:</p>
<ul>
<li><strong>We bring our own</strong> NVS, LittleFS, choice of the app slot, core dump, console, log and PSRAM tuning. Each uses
the formats of ESP-IDF, so the web tool, old settings and updates in both directions work.</li>
<li><strong>A driver sets every register that it needs</strong>, also those with a good reset value. The RTC domain, the pads and the
clocks of the ADC keep their values through a restart, a crash and flashing, so a missing setting can stay hidden
for months and then fail after a deep sleep. That is how the ADC first broke. The self-test clears that domain
before its results count.</li>
<li><code>esp-radio</code> is a release candidate, and pinned with <code>=</code>. ADC, LEDC, RMT, USB, DMA, PSRAM and sleep in <code>esp-hal</code>
are marked unstable. Read their changelog before an update.</li>
<li>The compiler for the ESP32-S3 is a fork, and <code>core</code> and <code>alloc</code> are built from source.</li>
<li>C code that is left: Espressif's radio libraries (only given out as binaries), the bootloader, and Lua.</li>
</ul>
<h2 id="tasks-and-layers">Tasks and layers</h2>
<p><strong>Async tasks (Embassy), not one thread for each task.</strong></p>
<ul>
<li>Internal RAM is what the remote runs out of first. Async tasks share the stack of their executor. A new task costs
a few hundred bytes, a thread several kilobytes.</li>
<li>A task waits for an event and is woken by it. Nobody looks at flags 10 to 100 times per second.</li>
<li>Drivers, network stack (<code>embassy-net</code>) and Bluetooth host (<code>trouble-host</code>) are made for it.</li>
<li>Tests run all tasks on one thread with a clock that the test moves. Tests of timeouts are exact and quick.</li>
</ul>
<p>The price: a task that does not reach its next <code>.await</code> holds up all others of its executor. So:</p>
<ul>
<li><strong>Five executors by urgency</strong>, and a limit for one step: 500 us on <code>Control</code>, 5 ms on <code>System</code>. Self-test images, and
builds with <code>PUBMOTE_DEBUG_MEMORY=1</code>, measure the longest step of the control and Bluetooth tasks.</li>
<li><strong>Flash writes have their own executor</strong> (<code>Worker</code>), so saves never hold up the stick.</li>
<li><strong>Slint has a core and an executor of its own</strong>, because it draws a frame in one go.</li>
<li><strong>Bluetooth has its own executor</strong>, one above <code>Control</code>. A write goes out at once, and never waits for the
console, touch or a slow I2C bus. On <code>Control</code> it would need a larger stack there, also on remotes that only use
ESP-NOW. The price is a stack of 10 KB that stays reserved after Bluetooth was used once.</li>
<li><strong>No interrupt executors</strong>: the stick curve needs floating point numbers, which are not safe in interrupts on this
chip.</li>
</ul>
<p><strong>The control path counts whole ticks of 1 ms</strong>, not microseconds from the call. So packets keep an even distance,
and tests can compare the exact tick of each packet.</p>
<p><strong>Tasks are permanent.</strong> They wait for a start signal. No start can fail for lack of memory, and the memory is not
cut into pieces by stacks that come and go.</p>
<p><strong>Layers only look down</strong>, and decisions are plain functions in <code>pm-core</code>. Both keep most of the code testable on a
computer. <code>check_boundaries.py</code> checks the layers, so they do not wear off.</p>
<p><strong>The control crate does not know the update code</strong> and the other way round: an update cannot touch the path from
the stick to the board.</p>
<h2 id="memory">Memory</h2>
<ul>
<li><strong>Small blocks internal, large ones in PSRAM.</strong> Blocks up to 512 bytes go to internal RAM first, larger ones to
PSRAM. 32 KB of internal RAM is kept back for DMA and the radio.</li>
<li><strong>Atomics and locks never in PSRAM.</strong> The atomic instruction of the ESP32-S3 (<code>s32c1i</code>) does not work there. So
<code>Arc</code> is forbidden in our code, and small blocks that core 0 asks for may use the reserve, because the radio
driver and Embassy put locks there. <code>heap::small_blocks_in_psram()</code> counts blocks that had to go to PSRAM after
all. It must be 0, and the radio refuses to start if it is not.</li>
<li><strong>The large blocks of a radio are kept when it stops</strong> (<code>RADIO_BLOCKS</code> in <code>hal/src/esp/heap.rs</code>). Bluetooth needs
blocks of 9.4 and 8.6 KB, Wi-Fi and ESP-NOW 7 and 4.6 KB. With time the free memory is in smaller pieces, and
<code>esp-radio</code> stops the firmware if it does not get a block. That happened after two changes between Bluetooth and
ESP-NOW, with 84 KB free. So a radio gets its large blocks before its driver starts, and without them the start
fails with an error. The next start of any radio uses the same blocks. Nothing is reserved for a radio that was
never used. For this, <code>esp-rtos</code> has the feature <code>alloc</code> in place of <code>esp-alloc</code>: its stacks would not come from
our heap otherwise. The self-test starts each radio while the memory is split into pieces of 8 KB.</li>
<li><strong>A second radio starts without a restart if it fits</strong> (<code>comms_has_memory_for</code>). If not, the Boards page asks for a
restart, and a pairing goes on after it.</li>
<li><strong>TLSF as heap algorithm.</strong> The default of <code>esp-alloc</code> walks a list of the free blocks with interrupts off. Slint
and Lua keep thousands of small blocks.</li>
<li><strong>Large async state on the heap.</strong> An <code>async fn</code> holds everything it waits for, and polling copies it. The I2C
future of 350 bytes cost 1.8 KB of stack in every layer above. <code>i2c::transfer</code> keeps it on the heap: 7 KB less
stack at the start, 6 KB less in the charger code.</li>
<li><strong><code>stack_check.py</code> in each build.</strong> It adds up the stack of the deepest calls of each task and stops the build if
too little is left. Two stacks were too small before that, and nothing else shows it before a crash. It cannot
follow calls through pointers, so the console command <code>stacks</code> shows the real use. Each thread
also needs 1 KB for interrupts, which use the stack of the running thread.</li>
<li><strong>32 KB instruction cache, 32 KB data cache with lines of 64 bytes.</strong> 64 KB of data cache would take 32 KB from
the heap.</li>
<li><strong>Optimised for size</strong> (<code>s</code>) with link-time optimisation. The chip crates use level 3: code that runs while the
flash is busy must be inlined, or it would end up in flash. So do the crates that draw, on boards that run from
PSRAM (<code>build.py</code>). From flash, the bigger code draws 1 to 3 % slower.</li>
<li><strong>All fonts and pictures stay in flash.</strong></li>
</ul>
<p>Stacks, with the deepest calls from the build and the rest measured by the self-test:</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Thread</th>
<th style="text-align:right">Stack</th>
<th style="text-align:right">Deepest calls</th>
<th>Never used, with 1 KB for interrupts</th>
</tr>
</thead>
<tbody>
<tr>
<td><code>system</code></td>
<td style="text-align:right">12 KB</td>
<td style="text-align:right">8,304</td>
<td>7,024 of 13,312</td>
</tr>
<tr>
<td><code>worker</code></td>
<td style="text-align:right">10 KB</td>
<td style="text-align:right">6,112</td>
<td>8,624 of 11,264</td>
</tr>
<tr>
<td><code>bluetooth</code></td>
<td style="text-align:right">10 KB</td>
<td style="text-align:right">6,448</td>
<td>8,256 of 11,264</td>
</tr>
<tr>
<td><code>control</code></td>
<td style="text-align:right">6 KB</td>
<td style="text-align:right">1,776</td>
<td>5,712 of 7,168</td>
</tr>
<tr>
<td><code>ui</code></td>
<td style="text-align:right">32 KB</td>
<td style="text-align:right">18,144</td>
<td>18,960 of 33,792</td>
</tr>
<tr>
<td><code>main</code>, ends after the start</td>
<td style="text-align:right">8 KB</td>
<td style="text-align:right">4,848</td>
<td>5,600 of 9,216</td>
</tr>
<tr>
<td><code>update</code>, in PSRAM, only during an update</td>
<td style="text-align:right">64 KB</td>
<td style="text-align:right">19,088</td>
<td>about 23,000 of 65,536, in a real update</td>
</tr>
</tbody>
</table></div>
<p>The self-test connects to nothing. The deepest calls of <code>system</code> need a Wi-Fi connection, those of <code>worker</code> a new game.</p>
<p>Before the radio starts, 119 KB of internal RAM are free. ESP-NOW and Wi-Fi take 36 KB, Bluetooth 48 KB, with their
threads. The image has 5.5 MB and leaves 24 % of its slot free.</p>
<h2 id="start-and-psram">Start and PSRAM</h2>
<ul>
<li><strong>PSRAM is tuned at each start.</strong> Octal PSRAM at 80 MHz needs a delay that differs between boards and chips. The
start tries 14 settings and takes one from the middle of those that work, as ESP-IDF does. A Pingumote takes
setting 4 of 2 to 6.</li>
<li><strong>A failed memory test means 40 MHz</strong>, which needs no tuning. If the start hangs there, the watchdog restarts the
remote, and the next start uses 40 MHz. The remote is slower then, but it runs.</li>
<li><strong>PSRAM of any maker is accepted</strong>, if it keeps data. <code>esp-hal</code> alone only takes chips of AP.</li>
<li><strong>The program code is copied to PSRAM</strong> on boards with enough of it, because flash is slow: 55 to 57 FPS, not 34 to 36
(measured with 0.9.18). The code keeps its addresses, so backtraces and update images do not change. If the copy is
wrong, the code stays in flash. <code>esp-hal</code> has no such option for this chip, so <code>hal/src/esp/code_ram.rs</code> does it.</li>
<li><strong>Constants stay in flash.</strong> In PSRAM they gave 0.12 FPS for 3 MB. So a flash write still stops both caches, and
code that runs meanwhile must be in internal RAM.</li>
<li><strong>The bootloader's RAM joins the heap</strong> after the start of the scheduler.</li>
<li><strong>Panel, touch controller, UI and motion sensor start at the same time.</strong> The splash screen is drawn while the
panel starts. <code>Boot complete</code> comes after 1.50 s.</li>
<li><strong>A touch controller that does not answer does not stop the start.</strong> The FT3168 goes to sleep some seconds after the
last touch and then often does not answer. On the Leafblaster it has no reset pin, so a restart can find it asleep.
It is tried again every 100 ms. The C++ firmware crashed and restarted there.</li>
<li><strong>After several crashes during the start, only the first core dump is kept.</strong> The others would erase the flash
each time and hide the cause.</li>
</ul>
<h2 id="control-path-and-radio">Control path and radio</h2>
<ul>
<li><strong>A failed stick reading</strong> keeps the last value for 200 ms, then the stick is neutral. One bad reading is no jolt,
and a broken stick does not drive on.</li>
<li><strong>A side of the stick without a range gives neutral.</strong> A bad calibration can leave no way between dead zone and
end. The division would give &quot;not a number&quot; or full speed.</li>
<li><strong>Unchanged data is repeated only every 100 ms</strong> while the link is up. That saves air time and battery. A change
goes out within 20 ms. The board counts the remote as lost after 1 s, so several packets in a row may get lost.
After a lost ESP-NOW frame the newest position goes out at once.</li>
<li><strong>Only one ESP-NOW frame is on its way.</strong> The next one waits until the driver is done with it, and then has the
newest stick position. A frame that the board does not answer takes 30 ms, so with a weak link frames queued up and
the stick lagged by almost half a second.</li>
<li><strong>At most six Bluetooth writes wait.</strong> A seventh fails, and the transmitter pauses 100 ms. So the board gets only
a few old stick positions after a stall.</li>
<li><strong>The settings of the radio are those of older firmware</strong>: ESP-NOW in station mode, no power save, transmit power
13 dBm (52), channels 1 to 14, no encryption, no long range mode. The calibration of the radio is kept in NVS, so
both can use it.</li>
<li><strong>The radio follows its temperature.</strong> Once a second, <code>hal/src/esp/phy_track.rs</code> lets the radio library correct the
frequency and the transmit power, as ESP-IDF does. <code>esp-radio</code> leaves this out, so a remote that gets warm would
slowly drift away from the board.</li>
<li><strong>Channel search</strong>: the saved channel for 3 s after a loss, then the next one every 200 ms. A new channel is saved
when the link is up, so the next start finds the board at once.</li>
<li><strong>Changing the channel runs on <code>Control</code></strong>, so the stick is not read during the call. It never happens while
connected.</li>
<li><strong>A filter sits between the Bluetooth controller and <code>trouble-host</code> 0.8</strong> (<code>hal/src/ble.rs</code>). Without it a peer
can crash the remote: an empty packet or a request that is too short reads past the end. The filter drops such
packets. It also stops endless questions after impossible answers, keeps the packet size (MTU) that boards are
used to, and reports why a connection failed. When a board asks for other connection parameters, as a VESC Express
does, the controller answers our reply with a connection handle that would also crash the stack. The filter removes
it.</li>
<li><strong>Bluetooth scans only when the old link has ended</strong>, and sends only when the whole service of the board is found.</li>
<li><strong>A flash write also holds back the radio interrupts.</strong> It masks the interrupts of both cores, 45 ms for an erase
as a rule, 400 ms at most. Received packets wait in the DMA buffers of the radio. <code>esp-hal</code> has no interrupts that
run while the flash is busy. So saves are small and rare. For the same reason, blocked interrupts give a warning
after 300 ms, and only the second time in a row a panic.</li>
</ul>
<h2 id="storage">Storage</h2>
<ul>
<li><strong>Our own NVS</strong> (<code>hal/src/nvs_flash</code>), as a copy of the behaviour of ESP-IDF, byte for byte. The crate <code>esp-nvs</code>
is good, but writes and repairs in its own order. Tests could then only compare contents, not bytes.</li>
<li><strong>A power loss during a save never loses a record.</strong> NVS keeps larger records in two parts. After an unlucky power
loss, ESP-IDF mistakes the old part for a copy of the new one and deletes both. Our search also compares the
number of the part. The format and the order of writes are the same. The tests cut the power at every single flash
operation.</li>
<li><strong>Our own LittleFS</strong> (<code>storage/src/littlefs</code>), without <code>unsafe</code>. The crate <code>littlefs-rust</code> failed the comparison
with the C library: it leaves out the forward checksum, keeps pointers to freed memory after a failed write, and
can loop for ever. Disk version 2.1, the same as before.</li>
<li><strong>Saves run in the background on <code>Worker</code>.</strong> Pairing data is copied, and two requests before the write become one.
Sleep and restart wait up to 2 s for them.</li>
<li><strong>A setting that this version does not know</strong> becomes a harmless value when it is read. Otherwise one unknown
value after a downgrade would block all saves.</li>
<li><strong>The list of games reads 256 bytes of each game</strong>, not the whole file. The list opens faster. A game with a
damaged end shows in the list and fails when it starts.</li>
<li><strong>A damaged file system gives an error</strong>, not a restart. It is never formatted by itself.</li>
</ul>
<h2 id="wi-fi-and-updates">Wi-Fi and updates</h2>
<ul>
<li><strong>TLS is <code>rustls</code></strong> with a crypto provider from the RustCrypto crates, and the trusted roots of Mozilla
(<code>webpki-roots</code>). TLS 1.2 and 1.3. Host name and chain are always checked. Dates are not, because the remote has
no clock.</li>
<li><strong>TLS has a thread of its own</strong> with 64 KB of stack in PSRAM and priority 1, below <code>Worker</code>. An update from GitHub
used 41 KB, because one certificate needs P-384. Flash writes go to
<code>Worker</code>, because their stack must be in internal RAM.</li>
<li><strong>The network has two tasks.</strong> <code>net_driver_task</code> moves packets, <code>net_task</code> serves the connection. In one task, a
waiting read would wake itself for ever and leave <code>Worker</code> no time.</li>
<li><strong>The TLS thread pauses for 1 ms before each long step</strong>, so the watchdog (5 s) only sees the longest single step. The
estimate for the longest one, a P-384 signature check, is 0.8 s. The image check pauses after every 64 KB.</li>
<li><strong>The image is checked once</strong>, before the slot is selected. A second check would read the same bytes again.</li>
<li><strong>A redirect from HTTPS to HTTP is refused.</strong></li>
<li><strong>A Wi-Fi start that fails half-way is undone</strong>, and a stop that fails is remembered. <code>esp-radio</code> alone would take
a half started driver for a good one. <code>hal/src/esp/wifi_core.rs</code> does it. The linker option <code>--wrap</code> leads the
calls there, so <code>esp-radio</code> stays unchanged.</li>
<li><strong>Received frames go to a queue of our own</strong> (<code>wifi_sta.rs</code>) that is emptied before the driver frees its memory.</li>
<li><strong>No WPA3-only and no &quot;Enhanced Open&quot; networks.</strong> Espressif built the Wi-Fi libraries for Rust without these
handshakes, and no setting changes that. Networks that allow WPA2 as well work. The ways out: a
<code>libwpa_supplicant.a</code> built from ESP-IDF with <code>CONFIG_WPA3_SAE</code> and <code>CONFIG_OWE_STA</code>, which must fit the driver
version of the crate, or a request to esp-rs.</li>
</ul>
<h2 id="bootloader">Bootloader</h2>
<p>It stays the one of ESP-IDF 6.1.1, built from the unchanged source with the settings in <code>firmware/bootloader</code>. An
update over the air never replaces it, so the firmware must start from old ones anyway. It does so from those of
0.9.0, 0.9.18, 0.11.0 and 0.12.0. A new bootloader would not make anything faster: clocks, PSRAM and the code copy
belong to the application.</p>
<p><strong>What it lacks: going back by itself after a bad update</strong> (<code>CONFIG_BOOTLOADER_APP_ROLLBACK_ENABLE</code>). Today a new
image counts as good at once, and if it cannot start, only USB helps. A new bootloader needs USB, or an application
that overwrites address 0 itself. If the power fails in that second, the remote only starts again after flashing
over USB.</p>
<h2 id="display">Display</h2>
<p><a href="/docs/render-performance/">Rendering performance</a> explains how a frame is drawn, and what was tried. In short:</p>
<ul>
<li>No frame buffer: lines go to small DMA buffers in internal RAM. Drawing into PSRAM was slower by almost half.</li>
<li>The UI loop owns the panel, so there is no lock. Brightness and sleep are requests between two frames. If there
are several, the last one counts.</li>
<li>Touch has a task of its own on the other core. It does not wait for the end of a frame. Moves that pile up become
one, a press or a release never gets lost.</li>
<li>A new screen rotation applies at once. A finger that is down during the change presses nothing. On a panel that is not
square, the pages are laid out again for the turned size.</li>
<li>The panel starts or the remote restarts. A dark display that seems to work would be worse.</li>
</ul>
<h2 id="games">Games</h2>
<p><strong>Lua is the original C code</strong> (5.5.0, 32-bit numbers), not a Rust interpreter. Those that exist use 64-bit numbers,
so the results of installed games would change. None counts memory in the same way, so the limit of 256 KB would
mean something else. A translation of 20,000 lines of C would be <code>unsafe</code> all over.</p>
<ul>
<li>
<p><code>lua/src/vm.rs</code> is a small safe interface. Lua reports errors with <code>longjmp</code>, which must not jump over Rust
functions. So a Rust function returns its failure, and the C part (<code>lua/c/shim.c</code>) raises the error.</p>
</li>
<li>
<p>The C library functions that Lua needs are written in Rust, and are the same on the computer and on the remote.</p>
</li>
<li>
<p>A game that runs out of memory stops with an error. The firmware goes on.</p>
</li>
<li>
<p><strong>A script cannot fill the stack.</strong> Lua allows 200 nested calls from C functions such as <code>string.gsub</code>. They need up
to 170 KB, but the thread has 32 KB, and the remote would crash. Now such a script stops with <code>C stack overflow</code>
while 13 KB are still free. A search pattern may have 100 parts instead of 200. The supplied games use 5 KB.</p>
</li>
</ul>
<h2 id="power">Power</h2>
<ul>
<li><strong>500 ms hold to start.</strong> The low-power coprocessor (ULP) watches the button from the moment of the wake, before the
bootloader has finished. So the hold is measured right, and a short tap leaves the display dark.</li>
<li><strong>The chip is slowed down before deep sleep.</strong> The delay of the PSRAM tuning only fits one clock. <code>sleep.rs</code> stops
core 1 and takes flash and PSRAM to 20 MHz first. If the chip does not sleep within 1 s, it restarts.</li>
<li><strong>An empty battery turns the remote off.</strong> A board with the SY6970 cuts the battery off at the first reading below
3.0 V. The others turn off after 5 s and five low readings in a row, as with the power button. One good reading or
USB power starts the count again. A reading below 2.0 V is a failed one. <strong>While somebody rides, the remote only
beeps.</strong></li>
<li><strong>The auto-off timer is a deadline.</strong> An input moves it, and wakes nobody.</li>
<li><strong>A hanging small task restarts the remote</strong> after 5 s. Power management shares its executor, so holding the
button for 10 s could not help then.</li>
</ul>
<h2 id="console-log-and-crash-reports">Console, log and crash reports</h2>
<ul>
<li><strong>The log must never hold up a task.</strong> Lines go to a buffer, and lines that do not fit are dropped and counted.
If a computer takes nothing for 1 s, output is dropped until it reads again. 50 ms, as in ESP-IDF, was too short: a busy
computer sometimes lost the answer to a command. Without a computer nothing waits.</li>
<li><strong>The console only runs while a computer is connected</strong>, and starts after the splash screen.</li>
<li><strong>Commands run one after the other.</strong> The reply waits for older log lines, so they cannot mix.</li>
<li><strong>A core dump has registers and stacks, no heap.</strong> The partition has 64 KB, a dump about 18 KB. The format is that
of ESP-IDF, so <code>esp-coredump</code> and the web tool read it. An async task shows as its executor.</li>
<li><strong>The report of a full stack names the thread.</strong> Often only the scheduler finds it, at the next change of thread.
Its message has nothing but addresses, and its own backtrace does not help. So the report shows the name and the
backtrace of the thread. If one stack alone is too large for the core dump, the dump keeps the newest part.</li>
<li><strong>The settings schema is in the firmware.</strong> The web tool asks for names, limits and choices, so it fits each
version. See <a href="/docs/settings-console/">Settings console</a>.</li>
<li><strong><code>SOURCE_DATE_EPOCH</code> fixes the build date</strong>, which is in UTC. The same source then gives the same image.</li>
</ul>
<h2 id="tests">Tests</h2>
<ul>
<li><strong><code>pm-hal</code> has a version for the computer</strong>, so tests and simulator run the real code of all other crates.</li>
<li><strong>Recorded data is the reference</strong> for packets, stick values, NVS, LittleFS and the charger registers. The files in
<code>firmware/tests/golden</code> come from the firmware up to 0.12 and from the libraries of ESP-IDF. The button part of
<code>input/inputs.txt</code> was recorded again when the double click no longer waited for a third press.</li>
<li><strong>The same bits</strong>, not nearly the same: the stick curve uses its own <code>powf</code> and <code>fmaf</code>, so a computer and the
remote give equal results. See <a href="/docs/testing/">Testing</a>.</li>
</ul>
<h2 id="optimisations-and-what-they-gave">Optimisations and what they gave</h2>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Optimisation</th>
<th>Effect</th>
<th>Measured with</th>
</tr>
</thead>
<tbody>
<tr>
<td>Code in PSRAM</td>
<td>34 to 36 -&gt; 55 to 57 FPS on the statistics page</td>
<td>0.9.18</td>
</tr>
<tr>
<td>Pages slide from two pictures in PSRAM</td>
<td>22 -&gt; 48 to 52 FPS while sliding</td>
<td>0.11.7</td>
</tr>
<tr>
<td>Each pixel of a slide is written once</td>
<td>2 ms less per frame</td>
<td>0.13.0</td>
</tr>
<tr>
<td>Slint 1.20</td>
<td>full redraws 7 to 18 % faster</td>
<td>0.12.0</td>
</tr>
<tr>
<td>Cache for text layout, in the Slint fork</td>
<td>+4.8 % FPS while scrolling the menu</td>
<td>0.10.4</td>
</tr>
<tr>
<td>Text masks, palettes, corner tables, direct bitmap lines, in the Slint fork</td>
<td>menu from 39 to 49 FPS, with all of these and the next row</td>
<td>0.10.4</td>
</tr>
<tr>
<td>Pause after a slow frame only if nothing else ran</td>
<td>+4.8 % FPS while scrolling</td>
<td>0.10.4</td>
</tr>
<tr>
<td>Arcs skip their empty centre</td>
<td>27.2 -&gt; 30.9 FPS on the statistics page</td>
<td>0.9.15, code in flash</td>
</tr>
<tr>
<td>Lists of visible items and covers are reused from line to line</td>
<td>+1.5 and +0.7 FPS</td>
<td>0.9.15, code in flash</td>
</tr>
<tr>
<td>Narrow areas fill the whole DMA buffer</td>
<td>18 -&gt; 6 transfers per frame, +4.8 % FPS</td>
<td>0.9.15</td>
</tr>
<tr>
<td>One DMA buffer for each changed area</td>
<td>93 -&gt; 14 to 20 transfers per frame</td>
<td>0.9.2</td>
</tr>
<tr>
<td>A transfer starts as soon as the bus is free</td>
<td>0.4 ms less waiting, +1 FPS</td>
<td>0.9.18</td>
</tr>
<tr>
<td>Pixels are drawn in the byte order of the panel</td>
<td>no swap of 3.9 ms for a full frame</td>
<td>0.9.2</td>
</tr>
<tr>
<td>No time stamp for each line</td>
<td>0.8 ms less per frame</td>
<td>0.9.2</td>
</tr>
<tr>
<td>Level 3 for the crates that draw</td>
<td>menu from 62.3 to 63.5 FPS, riding from 84.8 to 86.9 FPS at most, for 370 KB</td>
<td>0.13.3</td>
</tr>
<tr>
<td>I2C future on the heap</td>
<td>7 KB less stack at the start</td>
<td>0.13.0</td>
</tr>
<tr>
<td>Font tables as constants in flash</td>
<td>48 KB of internal RAM</td>
<td>0.10.1</td>
</tr>
<tr>
<td>Async tasks in place of threads</td>
<td>88 KB of internal RAM free on the menu (without two threads of the radio, 16 KB), before 25 to 33 KB</td>
<td>0.13.0</td>
</tr>
<tr>
<td>List of games reads 256 bytes of each</td>
<td>not measured</td>
<td></td>
</tr>
<tr>
<td>A colour of the colour slider is computed once per column</td>
<td>not measured</td>
<td></td>
</tr>
</tbody>
</table></div>
<p>The rows up to 0.12.0 were measured with the renderer of the older firmware, which was written in C++ and had the
same design. Do not add them up: each has another starting point. The original reports are in
<code>docs/render-performance.md</code> at tag <code>v0.12.1</code>.</p>
<h2 id="differences-to-firmware-012">Differences to firmware 0.12</h2>
<p>For users and developers who know the firmware up to 0.12, which was written in C++. Packets, settings, games, the web
tool and the pages are the same. An update over the air works in both directions, see <a href="/docs/ota/">OTA updates</a>.</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Difference</th>
<th>Reason</th>
</tr>
</thead>
<tbody>
<tr>
<td><strong>Wi-Fi networks that only allow WPA3, or &quot;Enhanced Open&quot;, cannot be used.</strong> Only updates need Wi-Fi</td>
<td><a href="#wi-fi-and-updates">Wi-Fi libraries</a></td>
</tr>
<tr>
<td><strong>A new screen rotation shows at once</strong>, and 90° and 270° fit on the 410 x 502 board</td>
<td>It needed a restart</td>
</tr>
<tr>
<td><strong>An empty battery turns off all boards</strong>, not only those with the SY6970</td>
<td>They beeped until the protection of the battery cut off</td>
</tr>
<tr>
<td><strong>A stick side without a range gives neutral</strong></td>
<td>It sent &quot;not a number&quot; or full speed</td>
</tr>
<tr>
<td><strong>A power loss during a save never loses boards or calibration</strong></td>
<td>Error in the NVS of ESP-IDF</td>
</tr>
<tr>
<td>Update and Wi-Fi pages, &quot;Cancel&quot; and switching off react at once</td>
<td>Tasks no longer look at flags every 100 to 200 ms</td>
</tr>
<tr>
<td>Deleting or choosing a board does not wait for the flash</td>
<td>Saves run in the background</td>
</tr>
<tr>
<td>The motion page shows the reading of the firmware, not one of its own</td>
<td>The page could swallow a tap</td>
</tr>
<tr>
<td><strong>An unchanged stick is sent every 100 ms over ESP-NOW</strong>, not every 500 ms</td>
<td>The board counts the remote as lost after 1 s, so two lost packets were enough</td>
</tr>
<tr>
<td><strong>Holding the button for 10 s does not turn the remote off during a ride</strong>, as long as telemetry arrives</td>
<td>The button is also a control</td>
</tr>
<tr>
<td>Holding the button for 10 s does not help if a small task hangs. The watchdog restarts the remote after 5 s</td>
<td>They share an executor</td>
</tr>
<tr>
<td>An update refuses redirects from HTTPS to HTTP, old encryption, and certificates with only a &quot;common name&quot;</td>
<td>Rules of <code>rustls</code></td>
</tr>
<tr>
<td>Names with invalid characters show a replacement character</td>
<td>Rust texts are always valid UTF-8</td>
</tr>
<tr>
<td>Numbers in a game can differ in the last binary digit</td>
<td>Another library for mathematical functions</td>
</tr>
<tr>
<td>Colours of the theme slider can differ by 1 of 255</td>
<td>Computed once per column</td>
</tr>
<tr>
<td>A log line can be missing after a flood of lines. The number of lost lines is shown</td>
<td><a href="#console-log-and-crash-reports">The log</a></td>
</tr>
<tr>
<td>Log lines of ESP-IDF parts (NVS, LittleFS, network) are gone. After a low supply voltage only the next start reports it</td>
<td>These parts no longer exist</td>
</tr>
<tr>
<td>A core dump has stacks only</td>
<td>The old dump did not fit into its partition</td>
</tr>
<tr>
<td>The build date in <code>version</code> is in UTC</td>
<td>Repeatable builds</td>
</tr>
<tr>
<td>Damaged Bluetooth packets get no answer</td>
<td><a href="#control-path-and-radio">The filter</a> drops them</td>
</tr>
<tr>
<td>A build also makes a <code>.merged.bin</code> on request, and there is a self-test image</td>
<td><a href="/docs/hardware-tests/">Hardware tests</a></td>
</tr>
</tbody>
</table></div>
`,headings:[{id:`platform`,title:`Platform`,level:2},{id:`tasks-and-layers`,title:`Tasks and layers`,level:2},{id:`memory`,title:`Memory`,level:2},{id:`start-and-psram`,title:`Start and PSRAM`,level:2},{id:`control-path-and-radio`,title:`Control path and radio`,level:2},{id:`storage`,title:`Storage`,level:2},{id:`wi-fi-and-updates`,title:`Wi-Fi and updates`,level:2},{id:`bootloader`,title:`Bootloader`,level:2},{id:`display`,title:`Display`,level:2},{id:`games`,title:`Games`,level:2},{id:`power`,title:`Power`,level:2},{id:`console-log-and-crash-reports`,title:`Console, log and crash reports`,level:2},{id:`tests`,title:`Tests`,level:2},{id:`optimisations-and-what-they-gave`,title:`Optimisations and what they gave`,level:2},{id:`differences-to-firmware-012`,title:`Differences to firmware 0.12`,level:2}]};export{e as default};