var e={source:`docs/development.md`,route:`development`,title:`Development`,group:`For developers`,description:`Set up the tools, build and flash the firmware, and find crashes.`,html:`<p>Everything to build, flash and debug the firmware. To see it without a remote, use the <a href="/docs/simulator/">simulator</a>.</p>
<ul>
<li><a href="#tools">Tools</a></li>
<li><a href="#vs-code">VS Code</a>: build, flash and log with one click</li>
<li><a href="#build">Build</a></li>
<li><a href="#flash">Flash</a></li>
<li><a href="#log-and-console">Log and console</a></li>
<li><a href="#crashes">Crashes</a>: backtrace and core dump</li>
<li><a href="#frame-rate-and-memory">Frame rate and memory</a></li>
<li><a href="#checks-before-a-pull-request">Checks before a pull request</a></li>
<li><a href="#live-preview-of-the-pages">Live preview of the pages</a></li>
<li><a href="#slint">Slint</a>: a local checkout, a new release</li>
<li><a href="#bootloader">Bootloader</a></li>
</ul>
<p>All commands start in the main folder of the repository, unless a <code>cd</code> says otherwise. <code>&lt;board&gt;</code> is the name of a
file in <code>firmware/boards</code> without <code>.toml</code>. <code>&lt;port&gt;</code> is the serial port of the remote, such as <code>COM4</code> or
<code>/dev/ttyACM0</code>.</p>
<h2 id="tools">Tools</h2>
<p>Use these versions. The workflows use them too (<code>.github/actions/firmware-toolchain/action.yml</code>).</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Tool</th>
<th>Version</th>
<th>For</th>
</tr>
</thead>
<tbody>
<tr>
<td><a href="https://rustup.rs" target="_blank" rel="noopener noreferrer">Rust</a></td>
<td>1.98.1</td>
<td>tests, simulator</td>
</tr>
<tr>
<td><a href="https://github.com/esp-rs/espup" target="_blank" rel="noopener noreferrer">espup</a></td>
<td>0.19.0</td>
<td>installs the next two</td>
</tr>
<tr>
<td>Rust for Xtensa</td>
<td>1.100.0.0</td>
<td>the firmware</td>
</tr>
<tr>
<td><code>xtensa-esp-elf</code> GCC</td>
<td>comes with espup</td>
<td>links the firmware, compiles Lua</td>
</tr>
<tr>
<td>Python</td>
<td>3.11 or later</td>
<td>the build tools</td>
</tr>
<tr>
<td><a href="https://github.com/espressif/esptool" target="_blank" rel="noopener noreferrer">esptool</a></td>
<td>5.7.0</td>
<td>makes the image, writes it to the remote</td>
</tr>
<tr>
<td><a href="https://github.com/earlephilhower/mklittlefs/releases/tag/3.2.0" target="_blank" rel="noopener noreferrer">mklittlefs</a></td>
<td>3.2.0</td>
<td>the file system with the games</td>
</tr>
</tbody>
</table></div>
<pre><code class="language-sh">rustup toolchain install 1.98.1 --component clippy --component rustfmt
cargo install espup --version 0.19.0 --locked
espup install --targets esp32s3 --toolchain-version 1.100.0.0
python -m pip install esptool==5.7.0
</code></pre>
<ul>
<li>
<p><strong>espup</strong> writes a script that puts the GCC into PATH: <code>export-esp.sh</code>, on Windows <code>export-esp.ps1</code>, in your home
folder. Run it in each shell that builds the firmware (<code>. ~/export-esp.sh</code>, <code>. ~\\export-esp.ps1</code>).</p>
</li>
<li>
<p><strong>esptool:</strong> the Python of Linux and Homebrew may refuse <code>pip</code> (&quot;externally managed&quot;). For <code>remote.py</code> and the
<a href="#vs-code">VS Code</a> extension you can put it into a folder instead. <strong>Check tools</strong> does the same:</p>
<pre><code class="language-sh">python -m pip install --upgrade --target build/remote/python esptool==5.7.0
</code></pre>
</li>
<li>
<p><strong>mklittlefs</strong> must be in PATH, or <code>MKLITTLEFS</code> must hold the path of the program.</p>
</li>
<li>
<p><strong>Linux:</strong> the Slint compiler needs <code>libfontconfig1-dev</code>. The window of the simulator also needs
<code>libxkbcommon-dev</code> and <code>libwayland-dev</code>.</p>
</li>
<li>
<p><strong>Windows:</strong> Rust needs the Visual Studio Build Tools with &quot;Desktop development with C++&quot;.</p>
</li>
<li>
<p><strong>macOS:</strong> <code>xcode-select --install</code>.</p>
</li>
<li>
<p>Tests and simulator need a C compiler for the computer, because the Lua interpreter is C.</p>
</li>
</ul>
<p>ESP-IDF is not needed.</p>
<h2 id="vs-code">VS Code</h2>
<ol>
<li>Install Rust and Python.</li>
<li>Open the folder of this repository. In <strong>Extensions</strong>, look for <strong>Pubmote</strong> under <strong>Recommended</strong> and choose
<strong>Install Workspace Extension</strong>.</li>
<li>Choose <strong>Check tools</strong> in the new <strong>Pubmote</strong> sidebar. It installs the other <a href="#tools">tools</a> that are missing or have
another version. For <strong>Simulator</strong> alone you can skip this.</li>
</ol>
<p>The extension is in <code>.vscode/extensions/pubmote</code>. It needs no build and is not in the marketplace. After you change it,
use <strong>Developer: Reload Window</strong>.</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Button</th>
<th></th>
</tr>
</thead>
<tbody>
<tr>
<td><strong>Board</strong></td>
<td>The remote you build for</td>
</tr>
<tr>
<td><strong>Port</strong></td>
<td>Where the remote is connected. <strong>Auto</strong> takes the one that you flashed before</td>
</tr>
<tr>
<td><strong>Build</strong></td>
<td>Also <code>Ctrl</code>+<code>Shift</code>+<code>B</code> (<code>Cmd</code>+<code>Shift</code>+<code>B</code> on a Mac). Compile errors show in <strong>Problems</strong></td>
</tr>
<tr>
<td><strong>Flash</strong></td>
<td>Builds and writes the application. Settings, pairings, Wi-Fi and games stay</td>
</tr>
<tr>
<td><strong>Flash and monitor</strong></td>
<td>The same, then shows the log</td>
</tr>
<tr>
<td><strong>Monitor</strong></td>
<td>Shows the log and takes <a href="#log-and-console">commands</a>. <code>Ctrl</code>+<code>C</code> ends it</td>
</tr>
<tr>
<td><strong>Simulator</strong></td>
<td>Builds the firmware for your computer and opens it in a window. Click again to restart, or use the stop button next to it. See <a href="#simulator">below</a></td>
</tr>
<tr>
<td><strong>Write file system</strong></td>
<td>Writes the games of <code>fs/games</code>. Replaces all games on the remote, also your own</td>
</tr>
<tr>
<td><strong>Erase everything and flash</strong></td>
<td><a href="#start-from-zero">Starts from zero</a></td>
</tr>
<tr>
<td><strong>Clean</strong></td>
<td>Deletes what Cargo compiled. The next build takes much longer</td>
</tr>
<tr>
<td><strong>Check tools</strong></td>
<td>See above</td>
</tr>
</tbody>
</table></div>
<p>The status bar shows the board and the port of the remote. Click them to choose others. Next to them are <strong>Build</strong>,
<strong>Flash</strong>, <strong>Flash and monitor</strong> and <strong>Monitor</strong>. For keys of your own, look for <code>Pubmote</code> in <strong>Preferences: Open Keyboard
Shortcuts</strong>.</p>
<ul>
<li><strong>Keep the vehicle switched off</strong>, see <a href="#flash">Flash</a>.</li>
<li>The first time you flash a remote, you choose its port. Later the extension takes this remote by itself. It asks again
at another USB socket, for another board, or if two known remotes are connected.</li>
<li>A monitor from here closes when you flash. Close other programs that use the port yourself. If the remote restarts or
sleeps, the monitor waits until it is back.</li>
<li>The extension finds the GCC of espup in your home folder. You do not need to run its script.</li>
<li>It also keeps the <a href="#live-preview-of-the-pages">live preview of the pages</a> up to date.</li>
</ul>
<p>Without VS Code: <code>python firmware/tools/remote.py flash monitor</code>, and <code>--help</code> for the other commands.</p>
<h3 id="simulator">Simulator</h3>
<p>The <a href="/docs/simulator/#whole-firmware">simulator</a> runs the whole firmware for the chosen board, without a remote. It needs
Rust, a C compiler and, on Linux, the libraries <a href="#tools">above</a>, but no tools for the chip. The first build takes a
few minutes. You can flash and monitor while it runs.</p>
<p>To write a game: open <strong>games</strong> in the list of the second window, start your game, and change its file in <code>fs/games</code>. It
starts again when you save. Errors are on the screen and in the terminal. Settings, pairing and high scores stay for
the next time.</p>
<h2 id="build">Build</h2>
<pre><code class="language-sh">python firmware/tools/build.py pingumote_esp32s3_touch_amoled_132
python firmware/tools/build.py --help      # all boards and options
python firmware/tools/build.py             # every board of a release
</code></pre>
<p>This compiles, makes the image, packs it and shows the memory use. It fails if the image does not fit, or if the
deepest calls of a task need more stack than its thread has (<code>firmware/tools/stack_check.py</code>). The results are in
<code>firmware/dist</code>:</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>File</th>
<th>Use</th>
</tr>
</thead>
<tbody>
<tr>
<td><code>&lt;board&gt;-v&lt;version&gt;.dev.zip</code></td>
<td>Everything for the web tool</td>
</tr>
<tr>
<td><code>&lt;board&gt;-v&lt;version&gt;.dev.bin</code></td>
<td>The application alone</td>
</tr>
<tr>
<td><code>&lt;board&gt;-v&lt;version&gt;.dev.elf</code></td>
<td>To read backtraces and core dumps. <strong>Keep it as long as the image is on a remote</strong></td>
</tr>
<tr>
<td><code>&lt;board&gt;-v&lt;version&gt;.dev.merged.bin</code></td>
<td>Only with <code>--merged</code>: the whole flash in one file</td>
</tr>
</tbody>
</table></div>
<p><code>dev</code> is the variant, see <code>--variant</code>. The version comes from <code>firmware/VERSION</code>.</p>
<p>To see only compile errors, start Cargo in the folder of the program. Only there it finds the settings for the chip:</p>
<pre><code class="language-sh">cd firmware/crates/firmware
PUBMOTE_BOARD=pingumote_esp32s3_touch_amoled_132 cargo +esp check --release
</code></pre>
<p>In PowerShell, set the variable first: <code>$env:PUBMOTE_BOARD = &quot;pingumote_esp32s3_touch_amoled_132&quot;</code>. Without it,
Cargo builds for the Pingumote.</p>
<h2 id="flash">Flash</h2>
<p><strong>Keep the vehicle switched off</strong> while you flash and test: the remote connects to a paired board by itself. For a
version that changes how the remote controls a board, follow the <a href="/docs/hardware-tests/">hardware tests</a>.</p>
<h3 id="keep-the-settings">Keep the settings</h3>
<pre><code class="language-sh">python -m esptool --chip esp32s3 -p &lt;port&gt; erase-region 0xE000 0x2000
python -m esptool --chip esp32s3 -p &lt;port&gt; write-flash 0x10000 firmware/dist/&lt;board&gt;-v&lt;version&gt;.dev.bin
</code></pre>
<p>The second command writes only the application. Settings, paired boards, Wi-Fi and games stay.</p>
<p>The flash has two places for the application, and an update over the air changes from one to the other. The first
command clears the note about which one starts, so that the remote starts the first one, at <code>0x10000</code>. You need it
once after an update over the air. <strong>Without it, the remote goes on starting the version of the update.</strong></p>
<p>The <a href="https://pubmote.com" target="_blank" rel="noopener noreferrer">web tool</a> can write the <code>.zip</code>. Without &quot;erase&quot;, settings and pairings stay too, but the
games are those of the package, and it does not change which application starts. So run the first command before it
if the remote had an update over the air.</p>
<h3 id="start-from-zero">Start from zero</h3>
<p>This writes the whole flash. <strong>It clears settings, pairings, Wi-Fi, high scores and your own games.</strong></p>
<pre><code class="language-sh">python firmware/tools/build.py --merged &lt;board&gt;
python -m esptool --chip esp32s3 -p &lt;port&gt; write-flash 0 firmware/dist/&lt;board&gt;-v&lt;version&gt;.dev.merged.bin
</code></pre>
<p>Never put a <code>.merged.bin</code> into a release, see <a href="/docs/releases/">releases</a>.</p>
<h3 id="the-computer-does-not-find-the-remote">The computer does not find the remote</h3>
<p>In deep sleep the USB port is off. Hold the power button for a second, or connect USB again, and start the command
at that moment. If the firmware crashes too early, connect GPIO 0 to ground (the BOOT button, if the board has one)
while you connect USB. Then the chip waits for <code>esptool</code>.</p>
<h2 id="log-and-console">Log and console</h2>
<p>The remote prints its log and takes commands on the same serial port. Use the terminal of the <a href="https://pubmote.com" target="_blank" rel="noopener noreferrer">web
tool</a>, which can also save the log, or the one that comes with <code>esptool</code>:</p>
<pre><code class="language-sh">python -m serial.tools.miniterm &lt;port&gt; 115200 --dtr 0 --rts 0
</code></pre>
<ul>
<li><code>--dtr 0 --rts 0</code> matters: these two lines can reset the remote when a program opens the port.</li>
<li><code>Ctrl</code> + <code>]</code> ends it. It also ends when the port goes away. Start it again then.</li>
<li>To save the log, add <code>| tee remote.log</code>, in PowerShell <code>| Tee-Object remote.log</code>.</li>
<li>The console starts after the splash screen. Type <code>help</code> for all commands, and <code>reboot</code> to see a start from the
beginning.</li>
<li>The log can contain network names and addresses. Look through it before you publish it.</li>
</ul>
<p>Useful commands:</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Command</th>
<th></th>
</tr>
</thead>
<tbody>
<tr>
<td><code>version</code></td>
<td>Version, variant, board, build ID</td>
</tr>
<tr>
<td><code>diagnostics</code></td>
<td>Free memory, the link to the board and the last connection logs as JSON</td>
</tr>
<tr>
<td><code>diagnostics clear</code></td>
<td>Empties these logs</td>
</tr>
<tr>
<td><code>stacks</code></td>
<td>How much of each stack was never used since the start</td>
</tr>
<tr>
<td><code>settings</code>, <code>save_settings</code></td>
<td>See <a href="/docs/settings-console/">settings console</a></td>
</tr>
<tr>
<td><code>coredump_info</code>, <code>coredump_print</code>, <code>coredump_erase</code></td>
<td>See below</td>
</tr>
<tr>
<td><code>crash</code></td>
<td>Crashes on purpose</td>
</tr>
</tbody>
</table></div>
<p><code>diagnostics</code> is also what the web tool saves with <strong>Download device diagnostics</strong>. The remote keeps the last 16 KB
of log lines about Bluetooth, Wi-Fi, connection, updates, memory and power in PSRAM, until it restarts. Lines of
settings and console are never in there. Three counters tell what is missing: <code>overwritten</code> (old lines that made
room), <code>truncated</code> (lines that were too long) and <code>dropped</code> (lines that came while the memory was in use).
<code>internal_min</code> is the least free internal memory since the start.</p>
<h2 id="crashes">Crashes</h2>
<p>After a crash the remote prints the reason and a backtrace, saves a core dump and restarts. If several starts in a
row crash, it keeps the core dump of the first one.</p>
<p><strong>You need the <code>.elf</code> file of exactly this build.</strong> The crash text ends with <code>ELF file SHA256:</code> and the first digits
of the hash of the right file.</p>
<h3 id="backtrace">Backtrace</h3>
<p>The terminal of the web tool decodes it when you load the <code>.elf</code> file there. On the command line, give all addresses
after <code>Backtrace:</code> to the tool of the GCC that espup installed:</p>
<pre><code class="language-sh">xtensa-esp32s3-elf-addr2line -pfiaC -e firmware/dist/&lt;board&gt;-v&lt;version&gt;.dev.elf 0x42015678:0x3fca0e00 0x42001234:0x3fca0e20
</code></pre>
<p>The functions that the compiler merged into others are listed with &quot;inlined by&quot;.</p>
<h3 id="core-dump">Core dump</h3>
<p>A core dump has the registers and stacks of all threads, but not all memory. A task of Embassy has no stack of its
own, so you see the thread that ran it.</p>
<p><code>coredump_info</code> in the console says whether there is one, and <code>coredump_print</code> prints its backtrace. To read all of
it, copy the partition from the remote and open it with <a href="https://github.com/espressif/esp-coredump" target="_blank" rel="noopener noreferrer">esp-coredump</a>
and <a href="https://github.com/espressif/binutils-gdb/releases" target="_blank" rel="noopener noreferrer">Espressif's GDB</a>, which espup does not install:</p>
<pre><code class="language-sh">python -m pip install esp-coredump
python -m esptool --chip esp32s3 -p &lt;port&gt; read-flash 0xFF0000 0x10000 coredump.bin
python -m esp_coredump --chip esp32s3 info_corefile --gdb xtensa-esp32s3-elf-gdb \\
  --core coredump.bin --core-format raw firmware/dist/&lt;board&gt;-v&lt;version&gt;.dev.elf
</code></pre>
<h2 id="frame-rate-and-memory">Frame rate and memory</h2>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Build with</th>
<th>Shows</th>
</tr>
</thead>
<tbody>
<tr>
<td><code>build.py --fps</code></td>
<td>The frame rate on the screen</td>
</tr>
<tr>
<td><code>build.py --perf-log</code></td>
<td>In the log, the average of 60 frames: time for layout, drawing and waiting for the panel, and the part of the screen that was drawn</td>
</tr>
<tr>
<td><code>PUBMOTE_DEBUG_MEMORY=1</code> in the environment</td>
<td>In the log, every 2 seconds: free memory, longest run of a task, and unused stack of each executor</td>
</tr>
</tbody>
</table></div>
<p>These are for development only. <a href="/docs/render-performance/">Render performance</a> explains the numbers.</p>
<p>For the use of flash and RAM, <code>build.py</code> prints a report. Compare two builds with</p>
<pre><code class="language-sh">python firmware/tools/size_report.py new.elf --compare old.elf
</code></pre>
<h2 id="checks-before-a-pull-request">Checks before a pull request</h2>
<p>The workflows run all of these. <a href="/docs/testing/">Testing</a> explains the tests.</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Check</th>
<th>Command</th>
</tr>
</thead>
<tbody>
<tr>
<td>Tests for one board</td>
<td><code>cd firmware</code>, then <code>PUBMOTE_BOARD=&lt;board&gt; cargo test --workspace</code></td>
</tr>
<tr>
<td>Simulator</td>
<td><code>python firmware/simulator/simulator.py test</code></td>
</tr>
<tr>
<td>Clippy</td>
<td><code>cargo clippy --workspace --all-targets -- -D warnings</code> in <code>firmware</code> and in <code>firmware/simulator</code>, <code>cargo clippy -- -D warnings</code> in <code>firmware/simulator/window</code></td>
</tr>
<tr>
<td>Clippy for the code that only the chip has</td>
<td>See below</td>
</tr>
<tr>
<td>Format</td>
<td><code>cargo fmt --all</code> in <code>firmware</code>, <code>firmware/crates/firmware</code>, <code>firmware/simulator</code>, <code>firmware/simulator/window</code> and <code>firmware/simulator/browser</code></td>
</tr>
<tr>
<td>Layers of the crates</td>
<td><code>python firmware/tests/tools/check_boundaries.py</code></td>
</tr>
<tr>
<td>Build tools, fonts</td>
<td><code>python -m unittest discover -s firmware/tests/tools -p &quot;test_*.py&quot;</code></td>
</tr>
<tr>
<td>Games</td>
<td><code>python -m pip install -r fs/games/requirements-dev.txt</code>, then <code>python -m unittest discover -s tests -p &quot;test_games.py&quot;</code></td>
</tr>
<tr>
<td>Web tool and server</td>
<td><code>pnpm install</code>, <code>pnpm lint</code>, <code>pnpm format:check</code>, <code>pnpm --filter @pubmote/firmware-tool test</code>, <code>pnpm --filter @pubmote/api test</code></td>
</tr>
</tbody>
</table></div>
<p>Use Rust 1.98.1 for the Cargo commands. Other versions format and warn differently. If your default is another one,
write <code>cargo +1.98.1</code>.</p>
<p>The parts of the hardware layer for the chip only compile with the Xtensa toolchain:</p>
<pre><code class="language-sh">cd firmware/crates/firmware
cargo +esp clippy --locked --release -- -D warnings
cargo +esp clippy --locked --release --manifest-path ../../Cargo.toml -p pm-app -- -D warnings
</code></pre>
<h2 id="live-preview-of-the-pages">Live preview of the pages</h2>
<p>The pages use properties that only <a href="https://github.com/techfoundrynz/slint" target="_blank" rel="noopener noreferrer">our fork of Slint</a> has, such as
<code>arc-center-x</code>. The language server in the Slint extension of VS Code does not know them and shows no preview. This
script gets the one of our fork, in the version that the firmware uses:</p>
<pre><code class="language-sh">python scripts/sync_slint_lsp.py
</code></pre>
<p>The <a href="#vs-code">Pubmote extension</a> runs it each time you open the folder, and asks to reload the window if there is a new
version. <code>--restore</code> goes back to the server of the Slint extension, and <code>--help</code> lists the other options.</p>
<blockquote>
<p><strong>Important</strong><br>
The script writes <code>.vscode/settings.json</code> new each time, from <code>.vscode/settings.shared.json</code>. Put settings for everybody
into the shared file, and your own into the user settings of VS Code.</p>
</blockquote>
<p>The preview shows shape and layout. It draws arcs in another way than the remote, so it says nothing about the exact
pixels.</p>
<h2 id="slint">Slint</h2>
<p>The renderer and the language are in <a href="https://github.com/techfoundrynz/slint" target="_blank" rel="noopener noreferrer">our fork</a>, not in this repository.</p>
<p><strong>Try a change</strong> with a checkout of the fork that has the same Slint version as the firmware:</p>
<pre><code class="language-sh">python firmware/tools/build.py --slint &lt;folder of the checkout&gt; &lt;board&gt;
</code></pre>
<p>This tells Cargo to take the Slint crates from that folder, for this build only (<code>patch</code> on the command line).
<code>Cargo.toml</code> and <code>Cargo.lock</code> stay as they are.</p>
<p><strong>Use a new release</strong> of the fork:</p>
<ol>
<li>Change the tag <code>mcu-v...</code> in each <code>Cargo.toml</code> that names it: <code>firmware</code>, <code>firmware/simulator</code>,
<code>firmware/simulator/window</code>, <code>firmware/simulator/browser</code> and <code>firmware/crates/firmware</code>. All must name the same
one.</li>
<li>Run <code>cargo fetch</code> in the first four folders and <code>cargo +esp fetch</code> in <code>firmware/crates/firmware</code>. It writes the five
<code>Cargo.lock</code> files.</li>
<li>Run the checks above. Commit the lock files too.</li>
</ol>
<h2 id="bootloader">Bootloader</h2>
<p>The bootloader is the one of ESP-IDF 6.1.1, without changes. <code>firmware/bootloader</code> holds it in four forms, for the
flash mode and the console of a board. The board file decides which one a package gets. An update over the air never
replaces the bootloader of a remote, so the firmware must also start from old ones.</p>
<p>You only build it again for another ESP-IDF version or other settings. The head of
<code>firmware/tools/build_bootloader.py</code> lists what that needs:</p>
<pre><code class="language-sh">python firmware/tools/build_bootloader.py --idf &lt;ESP-IDF folder&gt; --check    # compares with the files in the repository
python firmware/tools/build_bootloader.py --idf &lt;ESP-IDF folder&gt;
</code></pre>
<p>The same source always gives the same bytes.</p>
`,headings:[{id:`tools`,title:`Tools`,level:2},{id:`vs-code`,title:`VS Code`,level:2},{id:`simulator`,title:`Simulator`,level:3},{id:`build`,title:`Build`,level:2},{id:`flash`,title:`Flash`,level:2},{id:`keep-the-settings`,title:`Keep the settings`,level:3},{id:`start-from-zero`,title:`Start from zero`,level:3},{id:`the-computer-does-not-find-the-remote`,title:`The computer does not find the remote`,level:3},{id:`log-and-console`,title:`Log and console`,level:2},{id:`crashes`,title:`Crashes`,level:2},{id:`backtrace`,title:`Backtrace`,level:3},{id:`core-dump`,title:`Core dump`,level:3},{id:`frame-rate-and-memory`,title:`Frame rate and memory`,level:2},{id:`checks-before-a-pull-request`,title:`Checks before a pull request`,level:2},{id:`live-preview-of-the-pages`,title:`Live preview of the pages`,level:2},{id:`slint`,title:`Slint`,level:2},{id:`bootloader`,title:`Bootloader`,level:2}]};export{e as default};