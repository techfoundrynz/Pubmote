const e={source:"docs/testing.md",route:"testing",title:"Testing",group:"For developers",description:"The tests on your computer, and how to write one.",html:`<p>Most of the firmware also runs on a computer, so most tests need no remote. What they cannot show is real timing,
stack use, radio behaviour, and the code for the chip itself (<code>firmware/crates/hal/src/esp</code>). That needs an
<a href="#emulator">emulator</a> or a <a href="/docs/hardware-tests/">remote</a>.</p>
<p><a href="/docs/development/#checks-before-a-pull-request">Development</a> lists the commands for all checks.</p>
<h2 id="kinds-of-tests">Kinds of tests</h2>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Tests</th>
<th>Where</th>
<th>What they check</th>
</tr>
</thead>
<tbody>
<tr>
<td>Crates</td>
<td><code>firmware/crates/*/tests</code>, and <code>mod tests</code> in some files</td>
<td>Logic, drivers, tasks, storage, network and screens, against a fake chip</td>
</tr>
<tr>
<td>Whole firmware</td>
<td><code>firmware/simulator/tests</code></td>
<td>Start, stick, lost link, pairing, sleep, settings, a game, and the pages</td>
</tr>
<tr>
<td>Build tools</td>
<td><code>firmware/tests/tools/test_*.py</code></td>
<td>Boards, package, fonts, reports, and that every callback of the pages has a handler</td>
</tr>
<tr>
<td>Layers</td>
<td><code>firmware/tests/tools/check_boundaries.py</code></td>
<td>Which crate may use which other one, and where tasks and threads may start</td>
</tr>
<tr>
<td>Stack</td>
<td><code>firmware/tools/stack_check.py</code>, run by <code>build.py</code></td>
<td>That the deepest calls of each task fit into its stack</td>
</tr>
<tr>
<td>Pages in a browser</td>
<td><code>firmware/simulator/browser/browser_test.py</code>, <code>scripts/simulator_visuals.py</code></td>
<td>The browser simulator, and pictures of all pages before and after a change</td>
</tr>
<tr>
<td>Games</td>
<td><code>tests/test_games.py</code></td>
<td>The games with the preview on the computer. <code>firmware/crates/lua/tests/games.rs</code> runs them in the interpreter of the firmware</td>
</tr>
<tr>
<td>Radio link</td>
<td><code>firmware/tools/comms_sim.py</code>, <code>comms_sim_ble.py</code></td>
<td>A model of remote and board: lost packets, reconnect, change of channel</td>
</tr>
<tr>
<td>Web tool, server</td>
<td><code>firmware_tool/tests</code>, <code>api/tests</code></td>
<td>Settings protocol, flashing, release list</td>
</tr>
<tr>
<td>On a remote</td>
<td><a href="/docs/hardware-tests/">Hardware tests</a></td>
<td>Chips, power, radio, control</td>
</tr>
</tbody>
</table></div>
<h2 id="tests-of-the-crates">Tests of the crates</h2>
<pre><code class="language-sh">cd firmware
cargo test --workspace                          # for Pingumote
cargo test -p pm-control --test ble_test        # one file
</code></pre>
<ul>
<li><strong>The firmware is built for one board</strong>, also in tests. <code>PUBMOTE_BOARD=&lt;board&gt;</code> selects another one. CI runs all
tests for every board. Some tests only run for a board that has the part.</li>
<li><strong>Start Cargo in <code>firmware</code> or below.</strong> Only there it finds <code>firmware/.cargo/config.toml</code>, and without that the
Bluetooth code does not compile.</li>
<li><code>pm_hal::fake::start()</code> gives a test a fresh fake chip and a clock that only moves when the test says so. Tasks
run in a fixed order, and waiting takes no time. <a href="/docs/architecture/">Architecture</a> tells more.</li>
<li><code>PUBMOTE_LOG=1</code> shows the log of the firmware. Add <code>-- --nocapture</code> to the command.</li>
<li>The radio tests send random packets for 2 seconds. <code>PM_FUZZ_SECONDS=100</code> makes them longer.</li>
</ul>
<p>One test uses the real servers and is off by default. It only downloads:</p>
<pre><code class="language-sh">cargo test -p pm-net --test real_network -- --ignored --nocapture
</code></pre>
<h3 id="settings-protocol-of-the-web-tool">Settings protocol of the web tool</h3>
<p>The web tool can run its tests against the settings code of the firmware. In <code>firmware</code>, build the program for it:</p>
<pre><code class="language-sh">cargo build -p pm-services --example settings_console
</code></pre>
<p>Then set <code>SETTINGS_CONSOLE_TEST_BIN</code> to the full path of <code>firmware/target/debug/examples/settings_console</code> (with
<code>.exe</code> on Windows) and run <code>pnpm --filter @pubmote/firmware-tool exec vitest run tests/settingsProtocol.test.ts</code>.</p>
<h2 id="recorded-data">Recorded data</h2>
<p>Many tests compare the firmware with recorded data, which is called &quot;golden&quot; data. It is in <code>firmware/tests/golden</code>.
A test only reads it. <strong>If such a test fails, the behaviour has changed.</strong> Find out why. Do not make the data fit.</p>
<p>There are two kinds.</p>
<p><strong>Recorded from the C++ firmware 0.12.1</strong>, which this firmware replaced. Remotes, boards, settings and the web tool
rely on this behaviour. The programs that recorded it needed the C++ source and are gone. They are in commit
<code>47bb23b6</code> under <code>rust/tests/tools</code>, and the C++ source is at tag <code>v0.12.1</code>. If the behaviour changes on purpose,
change the lines of the data by hand, or replace the test by one that states the new behaviour.</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Data</th>
<th>Content</th>
</tr>
</thead>
<tbody>
<tr>
<td><code>radio/</code></td>
<td>Packets, and the times of all radio calls and log lines</td>
</tr>
<tr>
<td><code>input/</code></td>
<td>Stick, button, motion sensor, LED, buzzer, input pins of each board</td>
</tr>
<tr>
<td><code>settings/scripts.txt</code>, <code>console/settings.txt</code></td>
<td>Reading and saving settings, replies to the web tool</td>
</tr>
<tr>
<td><code>panel.txt</code>, <code>pmu_*.txt</code></td>
<td>Every access to display, touch and charger chips</td>
</tr>
<tr>
<td><code>screens.txt</code>, <code>charge_estimator.txt</code></td>
<td>Texts of the pages, remaining charge time</td>
</tr>
<tr>
<td><code>ota/cpp_settings.bin</code></td>
<td>Settings for the <a href="#update-from-012">update test</a></td>
</tr>
</tbody>
</table></div>
<p><strong>Recorded from ESP-IDF and other libraries</strong>, whose formats the firmware must keep:</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Data</th>
<th>From</th>
<th>Recorder in <code>firmware/tests/tools</code></th>
</tr>
</thead>
<tbody>
<tr>
<td><code>nvs/scripts.txt</code></td>
<td>Settings storage of ESP-IDF</td>
<td><code>nvs_ref/build.py</code>, <code>nvs_ref/generate.py</code></td>
</tr>
<tr>
<td><code>littlefs/scripts.txt</code>, <code>mklittlefs.img</code></td>
<td>littlefs, mklittlefs</td>
<td><code>lfs_ref/build.py</code>, <code>generate.py</code>, <code>make_image.py</code></td>
</tr>
<tr>
<td><code>ota/image_check.txt</code>, <code>ota/boot_select.txt</code></td>
<td>Image check and boot selection of ESP-IDF</td>
<td><code>image_ref/build.py</code>, <code>ota_ref/build.py</code></td>
</tr>
<tr>
<td><code>picolibc.txt</code></td>
<td>C library of ESP-IDF 6.1</td>
<td><code>picolibc/make.py</code></td>
</tr>
<tr>
<td><code>base/adc_curve.txt</code>, <code>base/psram_timing.txt</code>, <code>rtc_pads.txt</code></td>
<td>ESP-IDF</td>
<td><code>adc_curve_golden.c</code>, <code>psram_timing_golden.c</code>, <code>rtc_pads_golden.c</code></td>
</tr>
<tr>
<td><code>console/json.txt</code></td>
<td>cJSON 1.7.19</td>
<td><code>gen_json_golden.c</code></td>
</tr>
<tr>
<td><code>base/partitions.bin</code></td>
<td><code>gen_esp32part.py</code> of ESP-IDF 6.1.1</td>
<td>none</td>
</tr>
<tr>
<td><code>console/sessions.txt</code>, <code>console/commands.txt</code>, <code>wake_ulp_program.txt</code></td>
<td>Console and assembler of ESP-IDF</td>
<td>gone, as above</td>
</tr>
</tbody>
</table></div>
<p>You only need a recorder for a new version of a library, or for a longer run. What they need:</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Recorder</th>
<th>Needs</th>
</tr>
</thead>
<tbody>
<tr>
<td><code>nvs_ref</code>, <code>image_ref</code>, <code>ota_ref</code></td>
<td>Windows with Visual Studio 2022 (C++), and the ESP-IDF source</td>
</tr>
<tr>
<td><code>lfs_ref</code></td>
<td>The same, but the littlefs source in place of ESP-IDF</td>
</tr>
<tr>
<td><code>adc_curve_golden.c</code>, <code>psram_timing_golden.c</code>, <code>rtc_pads_golden.c</code></td>
<td>gcc and the ESP-IDF source</td>
</tr>
<tr>
<td><code>gen_json_golden.c</code></td>
<td>gcc and the cJSON source</td>
</tr>
<tr>
<td><code>picolibc</code>, <code>lua_xtensa</code></td>
<td>The <code>xtensa-esp-elf</code> toolchain and Espressif's QEMU</td>
</tr>
</tbody>
</table></div>
<p>The head of each file has the command. For longer runs, some tests read other data from the file in a variable:
<code>NVS_SCRIPTS</code>, <code>LFS_SCRIPTS</code>, <code>SETTINGS_SCRIPTS</code>, <code>PUBMOTE_JSON_GOLDEN</code>.</p>
<h2 id="emulator">Emulator</h2>
<p>These checks use <a href="https://github.com/espressif/qemu/releases" target="_blank" rel="noopener noreferrer">Espressif's QEMU</a>, version
<code>esp_develop_9.2.2_20260417</code>. Put <code>qemu-system-xtensa</code> into PATH, or its path into the variable <code>QEMU</code>. CI does not
run them. Run them after a change of the start-up, memory, crash handling or updates.</p>
<h3 id="start">Start</h3>
<pre><code class="language-sh">python firmware/tools/build.py --merged avaspark_esp32s3_touch_128
python firmware/tests/tools/boot_qemu.py firmware/dist/avaspark_esp32s3_touch_128-v&lt;version&gt;.dev.merged.bin
</code></pre>
<p>This starts the image and prints its log. It shows whether bootloader, memory, both cores and settings storage work.
It only works with avaspark, because QEMU cannot run octal PSRAM.</p>
<p>QEMU has no ADC. So an unchanged image restarts at the first measurement of the battery, and the script ends with
&quot;the firmware restarted&quot;. The head of the script lists what else is missing, and what to change for a test to get
further. <code>--send</code> sends a console command, and <code>--expect</code> fails if a text is not in the log.</p>
<h3 id="update-from-012">Update from 0.12</h3>
<p><code>ota_from_cpp.py</code> checks that a remote with firmware up to 0.12 can update to this one over the air, and go back:</p>
<pre><code class="language-sh">python firmware/tests/tools/ota_from_cpp.py &lt;release 0.12&gt;.zip firmware/dist/avaspark_esp32s3_touch_128-v&lt;version&gt;.dev.bin --image-ref &lt;exe&gt;
</code></pre>
<ol>
<li>The original image check of ESP-IDF accepts the image.</li>
<li>The bootloader of the old release starts it from the second place in the flash, and it reads the old settings.</li>
<li>Settings, games and the old application have the same bytes afterwards.</li>
</ol>
<p><code>&lt;exe&gt;</code> is the program that <code>image_ref/build.py</code> makes. The download itself is only tested in <code>pm-net</code> and on a remote.</p>
<h3 id="lua">Lua</h3>
<p><code>lua_xtensa/run.py</code> runs number formats, math functions, deeply nested scripts and the games in the interpreter,
compiled for the ESP32-S3. It also measures the stack that they need.
Its head has the commands.</p>
<h2 id="core-dump">Core dump</h2>
<p><code>check_coredump.py</code> checks that Espressif's own tools read a core dump of the firmware. It needs <code>pip install esp-coredump</code>, <a href="https://github.com/espressif/binutils-gdb/releases" target="_blank" rel="noopener noreferrer">Espressif's GDB</a> and any <code>.elf</code> file of the
firmware:</p>
<pre><code class="language-sh">python firmware/tests/tools/check_coredump.py --elf &lt;file&gt;.elf --gdb xtensa-esp32s3-elf-gdb
</code></pre>
<p>The dump is <code>firmware/tests/golden/base/coredump.bin</code>, which the test <code>coredump_format</code> of <code>pm-hal</code> writes. After a
change of the format on purpose, run <code>UPDATE_GOLDEN=1 cargo test -p pm-hal --test coredump_format</code> and then this
script.</p>
<h2 id="pictures-of-the-pages">Pictures of the pages</h2>
<p><code>compare_ui.py</code> draws the pages with the browser simulator, which reads the <code>.slint</code> files, and with the compiled
pages of the firmware. Both must look the same. It needs <code>pip install Pillow</code>:</p>
<pre><code class="language-sh">python firmware/tests/tools/compare_ui.py --output &lt;folder&gt;
</code></pre>
<p>With <code>--device-fonts</code> the second picture has the fonts of the remote. Then letters differ by a pixel or two.</p>
<h2 id="what-ci-runs">What CI runs</h2>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Workflow</th>
<th>When</th>
<th>What</th>
</tr>
</thead>
<tbody>
<tr>
<td>Firmware CI (<code>pull-request-ci.yml</code>)</td>
<td>Pull requests and <code>master</code>, for changes of the firmware</td>
<td>Layers, build tools, tests for every board, simulator for every panel size, an image for every board with stack check and size report, Clippy for the chip, settings protocol of the web tool</td>
</tr>
<tr>
<td>Format Check (<code>format-check.yml</code>)</td>
<td>Pull requests</td>
<td>rustfmt, Clippy</td>
</tr>
<tr>
<td>Simulator previews (<code>simulator.yml</code>)</td>
<td>Pull requests that change the pages, tags, releases</td>
<td>Browser simulator and its tests, pictures of all pages compared with the base</td>
</tr>
<tr>
<td>Game tests (<code>game-tests.yml</code>)</td>
<td>Changes of games</td>
<td><code>tests/test_games.py</code></td>
</tr>
<tr>
<td>Firmware Tool (<code>firmware-tool.yml</code>)</td>
<td>Changes of the web tool or of <code>docs</code></td>
<td>Format, lint, types, tests, build</td>
</tr>
<tr>
<td>Cloudflare Worker (<code>cloudflare-worker.yml</code>)</td>
<td>Changes of the server</td>
<td>The same for <code>api</code></td>
</tr>
</tbody>
</table></div>
<p>Firmware CI keeps the images of each pull request for 14 days as artifacts, one for each board.</p>
`,headings:[{id:"kinds-of-tests",title:"Kinds of tests",level:2},{id:"tests-of-the-crates",title:"Tests of the crates",level:2},{id:"settings-protocol-of-the-web-tool",title:"Settings protocol of the web tool",level:3},{id:"recorded-data",title:"Recorded data",level:2},{id:"emulator",title:"Emulator",level:2},{id:"start",title:"Start",level:3},{id:"update-from-012",title:"Update from 0.12",level:3},{id:"lua",title:"Lua",level:3},{id:"core-dump",title:"Core dump",level:2},{id:"pictures-of-the-pages",title:"Pictures of the pages",level:2},{id:"what-ci-runs",title:"What CI runs",level:2}]};export{e as default};
