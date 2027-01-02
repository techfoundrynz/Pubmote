var e={source:`docs/simulator.md`,route:`simulator`,title:`Simulator`,group:`For developers`,description:`Run the whole remote on your computer, or its pages in a browser.`,html:`<p>There are two:</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th></th>
<th>Runs</th>
<th>For</th>
</tr>
</thead>
<tbody>
<tr>
<td><a href="#whole-firmware">Whole firmware</a></td>
<td>All tasks of the firmware, in a window on your computer. Around it are a simulated board, charger, sensors and Wi-Fi</td>
<td>Trying the remote, developing, tests</td>
</tr>
<tr>
<td><a href="#pages-in-a-browser">Pages in a browser</a></td>
<td>Only the pages, with made-up data</td>
<td>Previews of pull requests and releases, comparing pictures</td>
</tr>
</tbody>
</table></div>
<p>Both need Rust, a C compiler and Python, see <a href="/docs/development/#tools">Development</a>. The first build takes a few
minutes. All commands start in the main folder of the repository. Results go to <code>build/</code>.</p>
<h2 id="whole-firmware">Whole firmware</h2>
<pre><code class="language-sh">python firmware/simulator/simulator.py run
</code></pre>
<p>In VS Code, use <strong>Simulator</strong> in the <a href="/docs/development/#vs-code">Pubmote sidebar</a>. It builds for the chosen board and keeps
its state in <code>build/simulator/state/&lt;board&gt;</code>. Delete this folder to start from the beginning. Without VS Code,
<code>python firmware/tools/remote.py simulator</code> does the same.</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Command</th>
<th>Does</th>
</tr>
</thead>
<tbody>
<tr>
<td><code>run</code></td>
<td>Opens the remote and a window with controls. This is the default</td>
</tr>
<tr>
<td><code>build</code></td>
<td>Only builds</td>
</tr>
<tr>
<td><code>test</code></td>
<td>Tests the start, stick, lost link, pairing, sleep, settings, a game and the pages</td>
</tr>
<tr>
<td><code>capture</code></td>
<td>Writes a picture of every page to <code>build/simulator/snapshots</code>, or to <code>--snapshot-dir &lt;folder&gt;</code></td>
</tr>
</tbody>
</table></div>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Option</th>
<th>Meaning</th>
</tr>
</thead>
<tbody>
<tr>
<td><code>--board &lt;board&gt;</code></td>
<td>Another board than the Pingumote: the name of a file in <code>firmware/boards</code>, without <code>.toml</code></td>
</tr>
<tr>
<td><code>--state &lt;folder&gt;</code></td>
<td>Keeps settings, high scores and pairing there for the next start. Without it, they last until you close the window</td>
</tr>
<tr>
<td><code>--new</code></td>
<td>Starts as a new remote. Otherwise it is calibrated and paired with the simulated board</td>
</tr>
<tr>
<td><code>--console</code></td>
<td>Connects the <a href="/docs/settings-console/">console</a> of the remote to your terminal</td>
</tr>
<tr>
<td><code>--script &lt;file&gt;</code></td>
<td>No windows: runs the commands in this file</td>
</tr>
</tbody>
</table></div>
<p>The log of the firmware appears in the terminal.</p>
<h3 id="controls">Controls</h3>
<ul>
<li><strong>Touch</strong>: click and drag on the remote.</li>
<li><strong>Stick</strong>: arrow keys, or the buttons and sliders in the other window. Tab and Shift+Tab go to the next and
previous item.</li>
<li><strong>Button</strong>: Enter. Escape is a double press. Hold Enter to turn the remote off, with both footpads off. 2 and 3 are
the other buttons of the remote, if it has them.</li>
<li><strong>Everything else</strong>: the window with controls sets speed, batteries, charging, signal strength, footpads and the
connection. It can also open any page, and choose what the board says about its lights: ready, none set up,
brightness from Refloat, or an old version that does not answer.</li>
<li><strong>Lock</strong>: the <a href="#scripts">script</a> command <code>board-lock</code> sets the lock of the board: <code>on</code>, <code>off</code>, <code>moved</code>, <code>alarm</code>,
<code>after-alarm</code>, <code>disabled</code> for a Refloat that is disabled by other means, <code>riding</code> for a board that refuses, or <code>old</code> for one that
does not answer.</li>
<li><strong>BMS</strong>: the board has one with 20 cells. The <a href="#scripts">script</a> command <code>bms</code> changes it: <code>bms 50 4.15 0.1</code> for 50
cells around 4.15 V that are up to 0.1 V apart, <code>bms old</code> for one that has gone quiet, and <code>bms off</code> for none.</li>
</ul>
<p>When the remote sleeps, Enter or the charger wakes it.</p>
<p>There are three Wi-Fi networks. &quot;Workshop&quot; has the password <code>pubmote-1234</code>, &quot;Guest&quot; is open, and &quot;Neighbour&quot; always
refuses. None leads to the internet, so a search for updates fails.</p>
<h3 id="games">Games</h3>
<p>All games of <code>fs/games</code> are installed at each start. Open them with <strong>games</strong> in the list of the window with controls,
or on the remote as <a href="/docs/games/">described there</a>. When you save, add or delete a file in <code>fs/games</code>, the
simulator takes it over at once, and a game on the screen starts again. Errors of a game are on the screen and in the log.
As on the remote, a high score is saved when you leave the game.</p>
<h3 id="scripts">Scripts</h3>
<p>A script has one command in each line, for example:</p>
<pre><code class="language-text">speed 28
wait 1000
screenshot stats.png
flick 0 1
status
quit
</code></pre>
<p>All commands are listed at the top of <code>firmware/simulator/src/commands.rs</code>.</p>
<h3 id="limits">Limits</h3>
<ul>
<li>Drivers, tasks, radio protocol and storage are the real ones. The chips below them are models in
<code>firmware/simulator/src</code>.</li>
<li>No Bluetooth board, only ESP-NOW. The tests of the control crate cover Bluetooth.</li>
<li>It says nothing about speed, memory or timing on the remote. A game that is too slow for the remote runs here, only
the limit of 200,000 steps stops it.</li>
<li>Vibration, sound, LED and brightness only show in the log.</li>
<li>It only knows the panel sizes of the boards. For others, use the browser simulator.</li>
</ul>
<h2 id="pages-in-a-browser">Pages in a browser</h2>
<pre><code class="language-sh">rustup toolchain install stable --target wasm32-unknown-unknown
python firmware/simulator/browser/browser.py serve
</code></pre>
<p>Then open <code>http://127.0.0.1:8080</code>. You can choose between 466x466, 240x240 and 410x502.</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Command</th>
<th>Does</th>
</tr>
</thead>
<tbody>
<tr>
<td><code>serve</code></td>
<td>Builds the page and serves it. <code>--port</code> changes the port. This is the default</td>
</tr>
<tr>
<td><code>build</code></td>
<td>Builds the page into <code>build/simulator/web-dist</code></td>
</tr>
<tr>
<td><code>run</code></td>
<td>Shows the same in a window, without a browser</td>
</tr>
<tr>
<td><code>capture</code></td>
<td>Writes a picture of every page to <code>--snapshot-dir</code></td>
</tr>
<tr>
<td><code>test</code></td>
<td>Checks the pages and their callbacks without a window</td>
</tr>
</tbody>
</table></div>
<p><code>run</code>, <code>capture</code> and <code>test</code> take a panel size with <code>--width</code> and <code>--height</code> (120 to 1200), and <code>--square</code> for one
without round edges. <code>--ui-root &lt;folder&gt;</code> draws the pages of another checkout.</p>
<p>No code of the firmware runs here. It reads the <code>.slint</code> files at the start and draws letters from the font files, so a
character that is missing on the remote still shows. See <a href="/docs/slint/#fonts">Fonts</a>.</p>
<h3 id="comparing-pictures">Comparing pictures</h3>
<pre><code class="language-sh">git worktree add ../base master
python scripts/simulator_visuals.py --base-root ../base
</code></pre>
<p>This draws all pages of both versions, in three panel sizes, and writes <code>build/visual-report/report/index.html</code>:
pictures before and after, changed pixels, and a slider between them. A pixel counts as changed if a colour differs
by more than 2 of 255 (<code>--pixel-threshold</code>). Changes are not an error, unless you add <code>--fail-on-change</code>. If drawing
fails, look at <code>build/visual-report/render.log</code>.</p>
<h3 id="tests">Tests</h3>
<pre><code class="language-sh">python -m pip install -r firmware/simulator/browser/requirements-test.txt
python -m playwright install chromium
python firmware/simulator/browser/browser.py build
python firmware/simulator/browser/browser_test.py --dist build/simulator/web-dist --output build/simulator/browser-tests
</code></pre>
<p>It opens the page in Chromium and swipes, opens settings and connects, for each panel size. The scripts for reports and
publication have tests too: <code>tests/test_simulator_visuals.py</code>, <code>tests/test_pages_publish.py</code> and
<code>node --test tests/simulator_publish_test.cjs</code>.</p>
<h3 id="previews-on-the-web">Previews on the web</h3>
<p>The workflow <strong>Simulator previews</strong> runs for pull requests that change the pages, and for tags and releases. It runs
the tests above and compares the pictures with the base of the pull request, or with the tag before. <strong>Publish
simulator previews</strong> then puts the result on GitHub Pages:</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>For</th>
<th>Address</th>
</tr>
</thead>
<tbody>
<tr>
<td>Pull request</td>
<td><code>https://pubmote.com/simulator/pr-&lt;number&gt;/</code></td>
</tr>
<tr>
<td>Release</td>
<td><code>https://pubmote.com/simulator/releases/&lt;tag&gt;/</code></td>
</tr>
</tbody>
</table></div>
<p>A comment on the pull request links to the preview and to the comparison, and so do the notes of a release. The
preview of a pull request only has its newest version. It goes away at the next push to <code>master</code> after the pull
request is closed, or within a day. That of a release stays as it is.</p>
<ul>
<li>The first workflow has no rights to write, also for pull requests from forks. The second only runs code from the
default branch, checks to which pull request or tag the result belongs, and copies static files.</li>
<li>The page of the web tool shares the same site. Both workflows wait for each other and keep the files of the other.</li>
<li>Rebuilding an old release by hand works for tags from <code>v0.13.0</code> on.</li>
</ul>
`,headings:[{id:`whole-firmware`,title:`Whole firmware`,level:2},{id:`controls`,title:`Controls`,level:3},{id:`games`,title:`Games`,level:3},{id:`scripts`,title:`Scripts`,level:3},{id:`limits`,title:`Limits`,level:3},{id:`pages-in-a-browser`,title:`Pages in a browser`,level:2},{id:`comparing-pictures`,title:`Comparing pictures`,level:3},{id:`tests`,title:`Tests`,level:3},{id:`previews-on-the-web`,title:`Previews on the web`,level:3}]};export{e as default};