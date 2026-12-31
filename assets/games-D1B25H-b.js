const t={source:"docs/installable-games.md",route:"games",title:"Games",group:"Using your remote",description:"Play the games, install more of them, or write one.",html:`<p>The games on the remote are Lua files in <code>fs/games</code>: Tetris, Flappy Penguin and Whack-a-Baguette. You can write your
own and install it without building the firmware. On the remote, they are under <strong>Menu &gt; About</strong>, five taps on the
version, <strong>Arcade</strong>.</p>
<ul>
<li><a href="#play-and-develop-on-a-computer">Play and develop on a computer</a></li>
<li><a href="#install">Install</a></li>
<li><a href="#writing-a-game">Writing a game</a></li>
<li><a href="#functions">Functions</a></li>
<li><a href="#limits">Limits</a></li>
<li><a href="#in-the-code">In the code</a></li>
</ul>
<h2 id="play-and-develop-on-a-computer">Play and develop on a computer</h2>
<p>You need Python 3.11 or later with Tk, which comes with the installer for Windows.</p>
<pre><code class="language-sh">python -m pip install -r fs/games/requirements-dev.txt
python scripts/play_game.py whack
</code></pre>
<p>The name is <code>tetris</code>, <code>flappy</code>, <code>whack</code>, or the path of your file. <code>--size 600</code> makes the window larger. The game
starts again when you save the file. Below it you see the memory of Lua and the number of drawing commands.</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Key</th>
<th>Does</th>
</tr>
</thead>
<tbody>
<tr>
<td>Enter, Space</td>
<td>The button</td>
</tr>
<tr>
<td>Arrows</td>
<td>The stick</td>
</tr>
<tr>
<td>Mouse</td>
<td>Touch and swipe</td>
</tr>
<tr>
<td>R, P, Escape</td>
<td>Start again, pause, close</td>
</tr>
</tbody>
</table></div>
<ul>
<li><strong>Tetris</strong>: swipe down in the middle to drop, up to hold, tap to turn.</li>
<li><strong>Whack</strong>: turn on the analog stick, choose a hole with the slider, and hit with Space.</li>
<li><strong>Flappy</strong>: button, stick or touch.</li>
</ul>
<p>This preview is not the remote. It uses Lua 5.4 with larger numbers, draws a little differently, and shows sound and
vibration as text. The <a href="/docs/simulator/#games">simulator</a> runs games with the Lua of the firmware, and also starts them
again when you save. Speed only shows on a remote.</p>
<p>Only run games that you trust: the preview does not lock them in safely.</p>
<p>Tests: <code>python -m unittest discover -s tests -p &quot;test_games.py&quot;</code>, and <code>cargo test -p pm-lua</code> in <code>firmware</code>.</p>
<h2 id="install">Install</h2>
<h3 id="with-the-web-tool-or-a-build">With the web tool or a build</h3>
<p>The <code>.zip</code> of each version has <code>littlefs.bin</code> with all games of <code>fs/games</code>. The web tool writes it with the
firmware. <strong>This replaces all files on the remote's file system, also your own games.</strong> High scores and settings
stay, unless you choose &quot;Erase flash&quot;.</p>
<p>An <a href="/docs/ota/">update over the air</a> only changes the firmware, not the games.</p>
<p>To make this file yourself, get <a href="/docs/development/#tools">mklittlefs</a>, then:</p>
<pre><code class="language-sh">python scripts/install_game.py --build-fs build/littlefs.bin fs/games/tetris.lua mygame.lua
python -m esptool --chip esp32s3 --port &lt;port&gt; write-flash 0xDF0000 build/littlefs.bin
</code></pre>
<p><code>0xDF0000</code> is the place of <code>littlefs</code> in <code>firmware/partitions.csv</code>. It has 2 MiB.</p>
<h3 id="one-game-over-usb">One game over USB</h3>
<blockquote>
<p><strong>Note</strong><br>
This is experimental. It failed with older firmware, and has not been tried on a remote with this one. If it fails, the installed games
stay as they are.</p>
</blockquote>
<p>Close other programs that use the port, then:</p>
<pre><code class="language-sh">python scripts/install_game.py --port &lt;port&gt; mygame.lua
python scripts/install_game.py --port &lt;port&gt; --remove mygame
</code></pre>
<p>Open the Arcade again to see the change. A game that runs changes at its next start. A high score stays when you
remove a game.</p>
<p>If the file system was never used, add <code>--format</code>. <strong>It deletes everything on it.</strong> The remote never does that by
itself.</p>
<p>The game goes over in small parts, with its size and a SHA-256 checksum. The remote writes it to another file and
only replaces the old game when all of it is right. The checksum finds errors. It does not tell who wrote the game.</p>
<h2 id="writing-a-game">Writing a game</h2>
<p>A game is one Lua file in UTF-8. Its first line describes it:</p>
<pre><code class="language-lua">-- pubmote-game {&quot;api&quot;:1,&quot;id&quot;:&quot;example&quot;,&quot;title&quot;:&quot;Example&quot;,&quot;version&quot;:&quot;1.0.0&quot;}
</code></pre>
<p>It must have these four functions:</p>
<pre><code class="language-lua">function init(best_score) end
function update(dt, joystick_x, joystick_y, joystick_supported) end
function event(kind, x, y) end
function draw() end
</code></pre>
<ul>
<li><strong><code>init</code></strong> runs once. Load textures here.</li>
<li><strong><code>update</code></strong> runs about 30 times per second. <code>dt</code> is the time since the last call in seconds. After a gap of more
than 0.25 seconds it is 0.033.</li>
<li><strong><code>event</code></strong> gets input: 0 button, 1 up, 2 down, 3 left, 4 right, 5 finger down, 6 finger up, 7 finger moved. <code>x</code>
and <code>y</code> are the place of the finger.</li>
<li><strong><code>draw</code></strong> draws the whole picture. It runs after <code>update</code> and <code>event</code>, unless they return <code>false</code>. Do that when
nothing has changed: it saves a lot of time.</li>
</ul>
<p>Places and sizes go from 0 to 100 across the display, for both directions. Panels can be round, so keep the corners
empty. Use ASCII for texts: other characters may be missing in the font. Put the Exit button where it fits with
<code>game.exit</code>.</p>
<p>The button acts at once, not after a wait for a second press. To leave a game: press once, then press and hold for
0.4 seconds.</p>
<h2 id="functions">Functions</h2>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Function</th>
<th></th>
</tr>
</thead>
<tbody>
<tr>
<td><code>game.rect(x, y, width, height, rgb, radius, border_width, border_rgb, alpha)</code></td>
<td>A rectangle. All after <code>rgb</code> can be left out. <code>alpha</code> is 0 to 255</td>
</tr>
<tr>
<td><code>game.text(x, y, width, text, rgb, font_size, height, monospace, bold)</code></td>
<td>Centred text. <code>height</code> is 8 if left out, 0 for the height of the text. With <code>width</code> 0, it starts at <code>x</code>. <code>font_size</code> is for a panel of 240 pixels</td>
</tr>
<tr>
<td><code>game.texture(id, width, height, data)</code></td>
<td>Loads a picture: RGBA, compressed with zlib, in Base64. Only outside of <code>draw</code></td>
</tr>
<tr>
<td><code>game.sprite(id, x, y, width, height, tint)</code></td>
<td>Draws a texture. <code>tint</code> colours it and can be left out</td>
</tr>
<tr>
<td><code>game.column(x, y, width, height, spacing, bottom_padding, rows)</code></td>
<td>Rows of text, one below the other. A row is <code>{text, font, rgb, mono, bold, height, cells, cell_size, wrap}</code>. <code>cells</code> is a grid of 4x4 colours</td>
</tr>
<tr>
<td><code>game.exit(x, y, width, height)</code></td>
<td>The Exit button</td>
</tr>
<tr>
<td><code>game.tone(hertz, milliseconds)</code></td>
<td>A tone</td>
</tr>
<tr>
<td><code>game.sequence({{hertz, milliseconds}, ...}, repeat)</code></td>
<td>Music</td>
</tr>
<tr>
<td><code>game.haptic(pattern)</code></td>
<td>Vibration: 0 single, 1 double, 2 triple click, 3 soft bump, 4 soft buzz, 5 strong buzz</td>
</tr>
<tr>
<td><code>game.save_score(score)</code></td>
<td>Keeps the best score. It is saved when the game ends</td>
</tr>
<tr>
<td><code>game.repeat_input(delay_ms, interval_ms)</code></td>
<td>In <code>init</code>: repeats down, left and right while the stick is held. Up never repeats. An interval of 0 turns it off</td>
</tr>
<tr>
<td><code>game.random(limit)</code></td>
<td>A number from 0 to <code>limit - 1</code></td>
</tr>
<tr>
<td><code>game.screen()</code></td>
<td>Width, height, square or not, has a stick, has a button</td>
</tr>
</tbody>
</table></div>
<p><code>rect</code>, <code>text</code>, <code>sprite</code>, <code>column</code> and <code>exit</code> only work in <code>draw</code>. There is no sound if the start-up sound is turned
off in the settings, and no vibration if <strong>UI haptics</strong> is.</p>
<p>Of Lua there are the base functions, <code>math</code>, <code>string</code> and <code>table</code>. There are no files, no network, no <code>require</code>, and
no <code>load</code>, <code>pcall</code>, <code>setmetatable</code>, <code>print</code> or <code>collectgarbage</code>. Numbers have 32 bits.</p>
<h2 id="limits">Limits</h2>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th></th>
<th>At most</th>
</tr>
</thead>
<tbody>
<tr>
<td>File</td>
<td>128 KiB, without NUL</td>
</tr>
<tr>
<td>First line</td>
<td>254 bytes</td>
</tr>
<tr>
<td><code>id</code></td>
<td>23 small letters, digits, <code>_</code> or <code>-</code></td>
</tr>
<tr>
<td><code>title</code>, <code>version</code></td>
<td>47 and 23 bytes</td>
</tr>
<tr>
<td>Games in the menu</td>
<td>12</td>
</tr>
<tr>
<td>Memory of Lua</td>
<td>256 KiB</td>
</tr>
<tr>
<td>Textures</td>
<td>16, together 256 KiB, each 256x256 and 32 KiB of Base64</td>
</tr>
<tr>
<td>Drawing commands for each picture</td>
<td>512</td>
</tr>
<tr>
<td>Text</td>
<td>96 bytes, size 8 to 28</td>
</tr>
<tr>
<td>Rows of a column</td>
<td>16</td>
</tr>
<tr>
<td>Time</td>
<td>20 ms for each call, 250 ms for <code>init</code>, and always 200,000 steps of Lua</td>
</tr>
<tr>
<td>Coordinates</td>
<td>-200 to 300</td>
</tr>
<tr>
<td>Tone</td>
<td>4000 Hz, 1 second</td>
</tr>
<tr>
<td>Music</td>
<td>128 notes</td>
</tr>
<tr>
<td><code>game.random</code></td>
<td>1,000,000</td>
</tr>
<tr>
<td>Score</td>
<td>1,000,000,000</td>
</tr>
<tr>
<td>Nested calls</td>
<td>They stop with <code>C stack overflow</code> when the stack is nearly full. 20 nested functions always work</td>
</tr>
<tr>
<td>Parts of a search pattern</td>
<td>100</td>
</tr>
<tr>
<td>Repeat of the stick</td>
<td>delay up to 1 second, interval 30 ms to 1 second</td>
</tr>
</tbody>
</table></div>
<p>A game that breaks a limit stops with a message. The firmware goes on.</p>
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
<td>Functions for games</td>
<td><code>crates/screens/src/screens/game_api.rs</code></td>
</tr>
<tr>
<td>Start, input, end</td>
<td><code>crates/screens/src/screens/game_screen.rs</code></td>
</tr>
<tr>
<td>Drawing</td>
<td><code>slint/ui/game.slint</code></td>
</tr>
<tr>
<td>Lua and its limits</td>
<td><code>crates/lua</code></td>
</tr>
<tr>
<td>Files, installing</td>
<td><code>crates/storage/src/game_store.rs</code>, <code>crates/services/src/game_store.rs</code></td>
</tr>
</tbody>
</table></div>
<p>The background of Whack is packed into the game as textures. After a change of the pictures in <code>fs/games/assets</code>,
run <code>python scripts/pack_game_assets.py</code>. It needs
<a href="https://github.com/slint-ui/slint/releases/tag/v1.18.1" target="_blank" rel="noopener noreferrer">Slint viewer</a> 1.18.1, in PATH or with its path in
<code>SLINT_VIEWER</code>.</p>
`,headings:[{id:"play-and-develop-on-a-computer",title:"Play and develop on a computer",level:2},{id:"install",title:"Install",level:2},{id:"with-the-web-tool-or-a-build",title:"With the web tool or a build",level:3},{id:"one-game-over-usb",title:"One game over USB",level:3},{id:"writing-a-game",title:"Writing a game",level:2},{id:"functions",title:"Functions",level:2},{id:"limits",title:"Limits",level:2},{id:"in-the-code",title:"In the code",level:2}]};export{t as default};
