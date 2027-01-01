const e={source:"docs/render-performance.md",route:"render-performance",title:"Render performance",group:"For developers",description:"How a frame is drawn, and how to measure it.",html:`<p>How a frame gets onto the panel, how fast that is, how to measure it, and what was tried. The code is in
<code>firmware/crates/screens/src/display</code>.</p>
<p>The older firmware had the same design in C++. The full reports of those measurements are in this file at tag <code>v0.12.1</code>.</p>
<h2 id="how-a-frame-is-drawn">How a frame is drawn</h2>
<p>On the ESP32-S3 there is no frame buffer. A full picture of 466x466 pixels needs 434 KB, which only fits into PSRAM,
and PSRAM is too slow to draw into.</p>
<ol>
<li>Slint finds out which areas have changed: at most three rectangles, rounded to even pixels because the panels
need that.</li>
<li>It draws them line by line, from top to bottom, straight in the byte order of the panel (RGB565, big endian).</li>
<li>The lines go into one of three buffers in internal DMA memory (<code>chunks.rs</code>), one for each rectangle. A buffer has
1/30 of the height of the panel: 14 lines and 13,048 bytes at 466x466. Lines are packed at the width of the
rectangle, so a narrow one gets more lines into a buffer.</li>
<li>As soon as a buffer is full or a rectangle has ended, and the bus is free, DMA sends it to the panel
(<code>hal/src/esp/lcd.rs</code>). Meanwhile the next lines are drawn into another buffer. One
transfer runs at a time. An interrupt wakes the UI at once when it ends.</li>
<li>The loop (<code>ui_loop.rs</code>) aims at 60 frames per second. After a frame that took too long, it pauses for 1 ms only
if nothing else has run on this core meanwhile, so that the watchdog is fed.</li>
</ol>
<p><strong>Slides between pages</strong> (<code>page_cache.rs</code>). Drawing two moving pages in each frame is too slow. So both are drawn
once into pictures in PSRAM, and each frame of the slide is put together from them, line by line.</p>
<ul>
<li>Only for slides to the side, and for the menu over the stats page. While a finger drags the menu, and after it lets go,
the menu is drawn the ordinary way, because drawing the pictures would stop it for a moment.</li>
<li>The two pictures take 868,624 bytes at 466x466, and 823,280 at 410x502. Dialogs, games and long operations free
the memory. If there is not enough, slides are drawn the ordinary way.</li>
<li>Drawing the pictures takes about 60 ms. The clock of the animations stands still meanwhile, so the slide does not
start with a jump.</li>
<li>The page that comes in is drawn again every 30 ms, so its values stay live. The page that leaves stands still, and so
does the stats page when it comes in: during a ride it changes all the time, and drawing it takes two frames.</li>
<li>Between slides, small changes are also copied into the picture of the page, so the next slide can start at once.
If more than half of the screen changes, that costs more than it saves, and the page is drawn again at the next
slide.</li>
<li>Nothing is copied while a page moves under a finger or on its way. When it has come to rest, the screen is drawn once
more, for a new picture.</li>
<li>The picture of the menu is kept for the way back, so that slide does not wait for a drawing. It is only used if the
menu still looks the same (<code>MenuLook</code>). <strong>A new value on the menu page must be added there</strong>, or the slide shows the old
one. When the menu leaves, the focus mark and the pressed look are taken out of its picture first.</li>
<li>A turn of the screen, or a new touch during the slide, ends it, and the ordinary drawing takes over.</li>
</ul>
<h2 id="numbers">Numbers</h2>
<p>Version 0.13.0 on a Pingumote (466x466), from the self-test image:</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th></th>
<th style="text-align:right">Time</th>
</tr>
</thead>
<tbody>
<tr>
<td>Full redraw</td>
<td style="text-align:right">33.4 ms</td>
</tr>
<tr>
<td>- layout, before the first line</td>
<td style="text-align:right">3.5 ms</td>
</tr>
<tr>
<td>- drawing the lines</td>
<td style="text-align:right">28.1 ms</td>
</tr>
<tr>
<td>- waiting for the panel</td>
<td style="text-align:right">0.5 ms</td>
</tr>
<tr>
<td>Sending 466x466 pixels, without drawing</td>
<td style="text-align:right">about 11 ms</td>
</tr>
</tbody>
</table></div>
<p>So drawing is the limit, not the bus. Small changes are what makes a page smooth: keep the changed area small.</p>
<p>Delivered frames per second. Those of version 0.13.3 come from the same remote:</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th></th>
<th style="text-align:right">0.13.3</th>
<th style="text-align:right">Older firmware</th>
</tr>
</thead>
<tbody>
<tr>
<td>Statistics page, 30 readings per second</td>
<td style="text-align:right">30, all drawn</td>
<td style="text-align:right"></td>
</tr>
<tr>
<td>Statistics page, values change as fast as possible</td>
<td style="text-align:right">85</td>
<td style="text-align:right">57 to 58 (0.9.18)</td>
</tr>
<tr>
<td>Scrolling the menu</td>
<td style="text-align:right">52</td>
<td style="text-align:right">48.7 (0.10.4)</td>
</tr>
<tr>
<td>Slide between two pages</td>
<td style="text-align:right">55 to 57</td>
<td style="text-align:right">48 to 52 (0.11.7)</td>
</tr>
</tbody>
</table></div>
<h2 id="measuring">Measuring</h2>
<pre><code class="language-sh">python firmware/tools/build.py --perf-log &lt;board&gt;   # or --fps, or both
</code></pre>
<p>Release images have neither. Measure with the same page, board and movement, more than once, and change one thing at
a time. A page on which nothing moves draws no frames.</p>
<p><strong><code>--fps</code></strong> shows on the screen how many frames per second really came out, over at least one second. Below are the
times of the last frame for layout, drawing and waiting, and the part of the screen that was drawn. With this
overlay, slides between pages do not use the pictures in PSRAM. To measure slides, use <code>--perf-log</code> alone.</p>
<p><strong><code>--perf-log</code></strong> writes the average of 60 frames to the log:</p>
<pre><code class="language-text">HEAP internal=... largest=... psram=...
Slint [60f avg]: ... us/frame (... fps) = prepare ... + render ... + copy 0 + wait ... + other ... | dirty ...% (peak ...%) in ... rects, ... lines, ... drawcalls costing ... us
</code></pre>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Value</th>
<th>Meaning</th>
</tr>
</thead>
<tbody>
<tr>
<td><code>internal</code>, <code>largest</code>, <code>psram</code></td>
<td>Free internal memory, its largest block, free PSRAM, in bytes</td>
</tr>
<tr>
<td><code>us/frame</code></td>
<td>Work for one frame. The <code>fps</code> behind it is what that work alone would allow, not what came out</td>
</tr>
<tr>
<td><code>prepare</code></td>
<td>Until the first line: which items are visible, layout, size of texts</td>
</tr>
<tr>
<td><code>render</code></td>
<td>Drawing the lines, or putting them together during a slide</td>
</tr>
<tr>
<td><code>copy</code></td>
<td>Always 0. Scripts that read the line expect it</td>
</tr>
<tr>
<td><code>wait</code></td>
<td>Waiting for the panel, because all buffers were full or at the end of the frame</td>
</tr>
<tr>
<td><code>other</code></td>
<td>The rest, with the time to start the transfers</td>
</tr>
<tr>
<td><code>dirty</code>, <code>peak</code>, <code>rects</code></td>
<td>Part of the screen that was drawn, the largest one, and the number of rectangles</td>
</tr>
<tr>
<td><code>lines</code></td>
<td>Lines drawn. Rectangles next to each other count twice</td>
</tr>
<tr>
<td><code>drawcalls</code></td>
<td>Transfers to the panel, and what starting them cost</td>
</tr>
</tbody>
</table></div>
<p>The code is in <code>perf.rs</code>. The self-test image also measures one full redraw, see <a href="/docs/hardware-tests/">Hardware tests</a>.</p>
<h2 id="with-a-framebuffer-for-faster-chips">With a framebuffer, for faster chips</h2>
<p><code>framebuffer = true</code> in the board file selects a second renderer (<code>frames.rs</code>). It is made for chips with faster PSRAM,
such as the ESP32-S31. <strong>No board uses it yet</strong>: Pubmote does not support that chip so far. It has only run on a
computer, never on a remote, so there are no numbers.</p>
<ol>
<li>Slint draws each line into internal RAM, and it is copied into the <em>canvas</em>, a full picture in PSRAM.</li>
<li>The changed parts are copied into one of two <em>frames</em>, also in PSRAM. A frame has stripes of 16 lines, and only
changed stripes are copied and sent.</li>
<li>A task on its own executor, <code>Display</code>, waits for the TE signal and sends the frame. Meanwhile the UI draws the next
one. If both frames are still waiting, the UI waits too, so it draws at most one picture per refresh.</li>
<li>Slides between pages are put together directly in a frame.</li>
</ol>
<p>Most panels have an output called TE (tearing effect). It gives a pulse each time the panel starts to show the next
picture. With <code>te</code> in the board file, no picture should tear, as long as the panel takes a frame faster than it shows
one. If the signal stays away for 50 ms, frames are sent without it, and the next try is 10 s later. Without <code>te</code>,
frames are sent at once.</p>
<p>It needs 1,329,032 bytes of PSRAM at 466x466, besides the pictures for slides. On the ESP32-S3 it would run, but slowly:
see &quot;A frame buffer in PSRAM&quot; <a href="#what-did-not-help">below</a>. A flash write there also stops the PSRAM, so a frame that
is being sent at that time may be damaged. Use it only to try the renderer out.</p>
<h2 id="what-did-not-help">What did not help</h2>
<p>Measured with the older firmware. The design is the same, so think twice before you try one of these again.</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Idea</th>
<th>Result</th>
</tr>
</thead>
<tbody>
<tr>
<td>A frame buffer in PSRAM</td>
<td>18 -&gt; 10 FPS</td>
</tr>
<tr>
<td>Other DMA buffers than three of 14 lines</td>
<td>18, 20 or 24 lines: at most +0.3 FPS. Four or five buffers: 0.5 FPS less</td>
</tr>
<tr>
<td>Smaller DMA buffers (6 to 12 lines)</td>
<td>+0.2 to +1.3 FPS, but picture errors were reported and never explained</td>
</tr>
<tr>
<td>Constants in PSRAM too, not only code</td>
<td>+0.12 FPS for 3 MB</td>
</tr>
<tr>
<td>PSRAM at 120 MHz</td>
<td>Random crashes. Espressif calls it experimental</td>
</tr>
<tr>
<td>Flash at 120 MHz</td>
<td>Does not work together with octal PSRAM</td>
</tr>
<tr>
<td>Font tables in PSRAM and not in flash</td>
<td>No gain</td>
</tr>
<tr>
<td>64 KB data cache</td>
<td>Takes 32 KB of internal memory from the heap</td>
</tr>
<tr>
<td>One large rectangle for several changes</td>
<td>Changed area from 20.5 to 29 %, slower</td>
</tr>
<tr>
<td>Many small rectangles around an arc</td>
<td>No gain: each costs a transfer</td>
</tr>
<tr>
<td>Finding the pixels of an arc by its angles</td>
<td>Slower</td>
</tr>
<tr>
<td>Time stamps for each line, to measure better</td>
<td>0.8 ms per frame. That is why <code>render</code> is computed from the rest</td>
</tr>
<tr>
<td>Highest optimisation level for the core of Slint</td>
<td>Slightly slower, and 59 KB more</td>
</tr>
</tbody>
</table></div>
<p><strong>What costs most in the menu is text</strong>: without it, scrolling went from 38.8 to 55.4 FPS before the text caches
existed. The fade under the header costs 3.2 FPS and was kept, because it looks better.</p>
<p>What did help is in the table of <a href="/docs/design-choices/#optimisations-and-what-they-gave">Design choices</a>.</p>
`,headings:[{id:"how-a-frame-is-drawn",title:"How a frame is drawn",level:2},{id:"numbers",title:"Numbers",level:2},{id:"measuring",title:"Measuring",level:2},{id:"with-a-framebuffer-for-faster-chips",title:"With a framebuffer, for faster chips",level:2},{id:"what-did-not-help",title:"What did not help",level:2}]};export{e as default};
