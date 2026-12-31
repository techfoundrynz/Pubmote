const e={source:"docs/slint.md",route:"slint",title:"Slint pages",group:"For developers",description:"Write and change the pages of the remote.",html:`<p>The pages are written in <a href="https://slint.dev" target="_blank" rel="noopener noreferrer">Slint</a>. The files are in <code>firmware/slint</code>: <code>app-window.slint</code> is the
root, and <code>ui/</code> has a file for each page and each part. The crate <code>pm-ui</code> (<code>firmware/crates/ui</code>) compiles them into
the firmware. The simulator and the browser preview use the same files.</p>
<ul>
<li><a href="#our-fork">Our fork</a></li>
<li><a href="#features-and-memory">Features and memory</a></li>
<li><a href="#fonts">Fonts</a></li>
<li><a href="#writing-pages">Writing pages</a></li>
<li><a href="#tests">Tests</a></li>
</ul>
<p>For the live preview in VS Code, a build with a local checkout of Slint, and a new release of the fork, see
<a href="/docs/development/#live-preview-of-the-pages">Development</a>. How a frame gets onto the panel is in
<a href="/docs/render-performance/">Render performance</a>.</p>
<h2 id="our-fork">Our fork</h2>
<p>We use <a href="https://github.com/techfoundrynz/slint" target="_blank" rel="noopener noreferrer">techfoundrynz/slint</a>, at the tag in <code>firmware/Cargo.toml</code>. It is a
release of Slint with a few changes to the software renderer and the compiler. Most of them make drawing faster on a
small chip.</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Change</th>
<th>Why</th>
</tr>
</thead>
<tbody>
<tr>
<td>Arcs: <code>arc-center-x</code>, <code>arc-center-y</code>, <code>arc-radius</code>, <code>arc-start-angle</code> and <code>arc-sweep-angle</code> of <code>Path</code></td>
<td>A ring is computed for each line, with no memory for a mask. Lines in its empty centre are skipped</td>
</tr>
<tr>
<td>A changed arc repaints only the part between the old and the new end</td>
<td>A dial is most of the screen</td>
</tr>
<tr>
<td>Parts of the page that cannot reach the changed area are not visited</td>
<td>Visiting them costs almost as much as if they were visible</td>
</tr>
<tr>
<td>Caches for text, colour tables and rounded corners</td>
<td>See below</td>
</tr>
<tr>
<td>The list of visible items is kept from line to line</td>
<td></td>
</tr>
<tr>
<td>Pictures, glyphs and filled areas are copied without general code for scaling and tiling</td>
<td></td>
</tr>
<tr>
<td>No dithering of gradients in the byte order of our panels</td>
<td>The noise more than doubles the work for a pixel</td>
</tr>
<tr>
<td>Paths need no large buffers on the stack</td>
<td>They took up to 29 KB, more than the UI thread has left</td>
</tr>
<tr>
<td><code>SLINT_FONT_PLAN</code> chooses the characters for each size</td>
<td>Large fonts take too much flash</td>
</tr>
<tr>
<td>A <code>slint-lsp</code> for each release</td>
<td>The live preview needs to know the arcs</td>
</tr>
</tbody>
</table></div>
<p>What each of them gave is in <a href="/docs/design-choices/#optimisations-and-what-they-gave">Design choices</a>.</p>
<h2 id="features-and-memory">Features and memory</h2>
<p><code>firmware/crates/ui/Cargo.toml</code> turns on:</p>
<ul>
<li><code>renderer-software</code>: the software renderer.</li>
<li><code>software-renderer-path</code>: arcs and other paths.</li>
<li><code>software-renderer-caches</code>: the caches of our fork. They are off by default there.</li>
<li><code>libm</code> and <code>unsafe-single-threaded</code> on the remote, which has no operating system. Only the UI thread may call Slint.</li>
</ul>
<p>The caches have fixed limits:</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Cache</th>
<th>Limit</th>
</tr>
</thead>
<tbody>
<tr>
<td>Text layout</td>
<td>24 texts, 8 KB</td>
</tr>
<tr>
<td>Finished text, as masks</td>
<td>64 KB, and 16 KB for each text. Colour, opacity and position can change without a new mask</td>
</tr>
<tr>
<td>Colour tables for transparent areas</td>
<td>8 tables, about 4.2 KB. Only for runs of 32 pixels or more, from the second time on</td>
</tr>
<tr>
<td>Rounded corners</td>
<td>4 shapes, about 4.2 KB</td>
</tr>
</tbody>
</table></div>
<p>If memory runs out, the renderer goes on without the cache.</p>
<h2 id="fonts">Fonts</h2>
<p>The remote has no font files. The compiler turns the letters into bitmaps, once for each size, and they stay in flash.
<code>firmware/crates/ui/build.rs</code> says which:</p>
<ul>
<li>Text sizes are 10, 11, 12, 14, 28, 48, 54 and 64 for a panel of 240 pixels. They grow with the shorter side of the
panel.</li>
<li><strong>Saira</strong> has all characters up to size 28. Sizes 48 and 64 only have digits, <code>.</code>, <code>,</code>, <code>-</code> and the space. Size 54
only has the letters of <code>pubmote</code>.</li>
<li><strong>JetBrains Mono</strong> has the sizes up to 28.</li>
<li><strong>Lucide</strong>, the icons, has size 14.</li>
</ul>
<p>&quot;All characters&quot; means letters, digits and punctuation of ASCII, <code>●</code>, <code>…</code>, and what the texts in the <code>.slint</code> files use.</p>
<blockquote>
<p><strong>Important</strong><br>
A character that is not embedded leaves a gap on the remote. The compiler does not see texts that Rust sets, so use only ASCII
there. If you need another size or character, change <code>build.rs</code>. The simulator shows the same letters as the remote, the
browser preview does not: it draws from the font files.</p>
</blockquote>
<p>How the font files were made is in <code>firmware/slint/fonts/README.md</code>.</p>
<h2 id="writing-pages">Writing pages</h2>
<ul>
<li><strong>Sizes</strong> come from <code>Theme</code> (<code>ui/theme.slint</code>), for example <code>Theme.font-12</code>, or are multiplied with <code>Theme.scale</code>.
A page must work on round and on square panels.</li>
<li><strong>Keep the changed area small.</strong> Only changed elements are drawn again. A value that changes often should not move
others.</li>
<li><strong>Arcs</strong>: use <code>ArcGauge</code> (<code>ui/arc-gauge.slint</code>). It describes the arc twice, as a path and with the <code>arc-</code>
properties. Only our renderer knows these. A stock Slint draws the path.</li>
<li><strong>Text is what costs most</strong> while something scrolls. Transparent layers, shadows and fades cost too.</li>
<li><strong>Gestures</strong>: use <code>GestureArea</code> and <code>Pager</code>. A finger that goes back by more than 10 pixels cancels the swipe. The
position at the release counts, also if no move came before it.</li>
<li><strong>Every page must work with the stick alone.</strong> See <a href="/docs/stick-navigation/">Joystick navigation</a>.</li>
<li><strong>Vibration</strong>: the shared controls report touches and steps of the stick to <code>Haptics</code> (<code>ui/haptics.slint</code>). A page
only calls it for its own <code>TouchArea</code> or its own handling of keys.</li>
<li><strong>Values and callbacks</strong> between Rust and the pages go through the global <code>UiState</code> in <code>app-window.slint</code>. A
callback without a handler does nothing and gives no error, but a test finds it.</li>
<li><strong>Slides</strong> between pages of the same row use pictures of both pages, see
<a href="/docs/render-performance/#how-a-frame-is-drawn">Render performance</a>. Dialogs, games and the page for long operations
turn that off.</li>
</ul>
<h2 id="tests">Tests</h2>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Test</th>
<th>Checks</th>
</tr>
</thead>
<tbody>
<tr>
<td><code>cargo test -p pm-ui</code> in <code>firmware</code></td>
<td>Swipes, focus, keyboard and slides with the real pages, and the letters of the wordmark</td>
</tr>
<tr>
<td><code>python -m unittest discover -s firmware/tests/tools -p &quot;test_*.py&quot;</code></td>
<td>Fonts for each panel size, and that each callback has a handler</td>
</tr>
<tr>
<td><a href="/docs/simulator/">Visual comparison</a></td>
<td>Pictures of the pages before and after a change</td>
</tr>
<tr>
<td><code>tests/software-renderer-cache</code> and the unit tests in <code>internal/renderers/software</code>, in the fork</td>
<td>The renderer itself</td>
</tr>
</tbody>
</table></div>
`,headings:[{id:"our-fork",title:"Our fork",level:2},{id:"features-and-memory",title:"Features and memory",level:2},{id:"fonts",title:"Fonts",level:2},{id:"writing-pages",title:"Writing pages",level:2},{id:"tests",title:"Tests",level:2}]};export{e as default};
