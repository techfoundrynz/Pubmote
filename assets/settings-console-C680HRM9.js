const e={source:"docs/settings-console.md",route:"settings-console",title:"Settings console",group:"For developers",description:"Read and change the settings over USB.",html:`<p>The commands <code>settings</code> and <code>save_settings</code> read and change the settings over USB. The web tool uses them, and so
can you, see <a href="/docs/development/#log-and-console">Development</a>.</p>
<p>The firmware describes its settings itself: names, limits, choices. The web tool builds its page from that. It has
no list of its own, so it fits each version and each board.</p>
<ul>
<li><a href="#reading">Reading</a></li>
<li><a href="#saving">Saving</a></li>
<li><a href="#what-a-save-does">What a save does</a></li>
<li><a href="#backups">Backups</a></li>
<li><a href="#adding-a-setting">Adding a setting</a></li>
<li><a href="#in-the-web-tool">In the web tool</a></li>
<li><a href="#tests">Tests</a></li>
</ul>
<h2 id="reading">Reading</h2>
<pre><code class="language-text">settings [id]
</code></pre>
<p>The answer is one line of JSON:</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Member</th>
<th>Content</th>
</tr>
</thead>
<tbody>
<tr>
<td><code>kind</code></td>
<td><code>settings</code></td>
</tr>
<tr>
<td><code>version</code></td>
<td><code>SETTINGS_VERSION</code>, today 1. It goes up when the format or the meaning of a setting changes</td>
</tr>
<tr>
<td><code>fields</code></td>
<td>A description of each setting, see below</td>
</tr>
<tr>
<td><code>values</code></td>
<td>The value of each setting</td>
</tr>
<tr>
<td><code>warning</code></td>
<td>A warning about the pins, or empty</td>
</tr>
<tr>
<td><code>id</code></td>
<td>The id from the request, if there was one</td>
</tr>
</tbody>
</table></div>
<p>Each field has <code>key</code>, <code>label</code>, <code>group</code>, <code>description</code>, <code>type</code> and <code>readOnly</code>, and more for its type:</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th><code>type</code></th>
<th>More members</th>
<th>Value</th>
</tr>
</thead>
<tbody>
<tr>
<td><code>string</code></td>
<td><code>maxBytes</code> in UTF-8, <code>secret</code></td>
<td>Text</td>
</tr>
<tr>
<td><code>range</code></td>
<td><code>min</code>, <code>max</code>, <code>color</code> (a colour as 0xRRGGBB)</td>
<td>Integer</td>
</tr>
<tr>
<td><code>integer</code></td>
<td><code>options</code>: a list of <code>value</code> and <code>label</code></td>
<td>One of the values</td>
</tr>
<tr>
<td><code>list</code></td>
<td><code>maxItems</code>, <code>items</code>: the fields of one entry</td>
<td>List of objects</td>
</tr>
</tbody>
</table></div>
<ul>
<li>The choices for pins are those of the board.</li>
<li>The modes for dimming, HBM and LED only appear if the board has the parts for them.</li>
<li><strong><code>readOnly</code></strong> marks calibration and paired boards. The web tool shows them, but only changes them when it
restores a backup. You set them on the remote.</li>
<li><code>stick_expo</code> is in hundredths, <code>imu_offset_x</code> and so on in thousandths.</li>
</ul>
<h2 id="saving">Saving</h2>
<pre><code class="language-text">save_settings &lt;json&gt; [id]
</code></pre>
<p>The JSON is an object with the settings that change. It must be <strong>one argument</strong>: put it in quotes, and a backslash
before each quote and each backslash inside.</p>
<pre><code class="language-text">save_settings &quot;{\\&quot;bl_level\\&quot;:200,\\&quot;js_x_gpio\\&quot;:-1}&quot;
</code></pre>
<p>The answer is one line: <code>kind</code> is <code>settings_result</code>, with <code>version</code>, <code>ok</code>, and <code>error</code> if <code>ok</code> is false.</p>
<ul>
<li><strong>The line has at most 2047 bytes.</strong> The web tool splits larger changes into several commands.</li>
<li><strong>Only ASCII arrives.</strong> The console drops other letters. In JSON you can write them as <code>\\u00e9</code>, with two
backslashes in the command.</li>
<li><strong>The id</strong> has 1 to 32 letters, digits, <code>_</code> or <code>-</code>. The answer repeats it, so a late answer is not taken for that
of a newer request.</li>
<li>Unknown or double settings, wrong values, NUL and deeper nesting give an error.</li>
</ul>
<h2 id="what-a-save-does">What a save does</h2>
<p><strong>The remote checks everything first.</strong> If one value is wrong, it changes nothing.</p>
<p>Then it saves and applies in this order: pins, calibration of the stick, calibration of the motion sensor, paired
boards, then the others. A changed pin resets the calibration of its axis, so a calibration from the same command
must come after it.</p>
<ul>
<li>A new value works at once. The start-up sound plays at the next start.</li>
<li>Pins and their calibration are saved together in one record. A power loss cannot mix old and new.</li>
<li><strong>If the flash fails half-way, the changes before that stay.</strong> The answer says so. Read the settings again.</li>
<li>If the paired boards change, the remote connects to the default board, or disconnects if there is none.</li>
</ul>
<h2 id="backups">Backups</h2>
<p><strong>Save config backup</strong> in the web tool writes all values to a JSON file, <strong>with the Wi-Fi password and the pairing
codes</strong>. <strong>Restore config backup</strong> reads the settings of the remote, puts in what fits from the file, and shows the
result before you save.</p>
<ul>
<li>Settings that are not in the backup keep their value.</li>
<li>Unknown settings, and values that the remote does not allow, are left out and listed.</li>
<li>The file has <code>&quot;format&quot;: &quot;pubmote-settings&quot;</code> and the version of the settings. If <code>SETTINGS_VERSION</code> goes up, add a
step to <code>migrations</code> in <code>firmware_tool/src/services/settingsBackup.ts</code>.</li>
</ul>
<h2 id="adding-a-setting">Adding a setting</h2>
<ol>
<li>Add it to <code>DeviceSettings</code> in <code>firmware/crates/settings/src/types.rs</code>, and a setter in <code>state.rs</code>.</li>
<li>Add a line to <code>fields()</code> in <code>schema.rs</code>: key, texts, choices, how to read and apply it. Storage, limits, console
and web tool all follow from this line.</li>
<li>Load it in <code>records.rs</code>, with a default for remotes that do not have it yet.</li>
<li>If it is on the Settings page, add it to <code>firmware/slint/ui/settings.slint</code> and
<code>crates/screens/src/screens/settings_screen.rs</code>.</li>
</ol>
<p><strong>Never change a key or the meaning of a value.</strong> Remotes and backups that are out there have them. How each record
is stored is checked with data from older firmware, see <a href="/docs/testing/">Testing</a>.</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Part</th>
<th>File in <code>firmware/crates</code></th>
</tr>
</thead>
<tbody>
<tr>
<td>Description, checks, saving</td>
<td><code>settings/src/schema.rs</code></td>
</tr>
<tr>
<td>The two commands</td>
<td><code>services/src/settings_console.rs</code></td>
</tr>
<tr>
<td>Records in the flash</td>
<td><code>settings/src/records.rs</code>, <code>settings/src/store.rs</code></td>
</tr>
<tr>
<td>Which pins are possible</td>
<td><code>settings/src/input_pins.rs</code></td>
</tr>
</tbody>
</table></div>
<h2 id="in-the-web-tool">In the web tool</h2>
<p>The code is in <code>firmware_tool/src/services</code>: <code>settingsProtocol.ts</code>, <code>settingsBackup.ts</code> and <code>espService.ts</code>.</p>
<ul>
<li>Commands wait for each other, also those for auto-complete and for information about the device.</li>
<li>If you cancel, the tool still reads the old answer up to the next prompt before it sends something new.</li>
<li>If no prompt comes within 7 seconds, the tool sends an empty line before the next command and waits until no more
prompts come. If none comes within 3 seconds, that command fails as busy. The connection stays open.</li>
<li>After a save it reads the settings again, also after an error.</li>
</ul>
<h2 id="tests">Tests</h2>
<p>In <code>firmware</code>:</p>
<pre><code class="language-sh">cargo test -p pm-services --test settings_console --test settings_golden --test console
cargo test -p pm-settings
</code></pre>
<p>In the main folder, for the web tool:</p>
<pre><code class="language-sh">pnpm --filter @pubmote/firmware-tool test
pnpm --filter @pubmote/firmware-tool typecheck
</code></pre>
<p><a href="/docs/testing/">Testing</a> also explains how to run the tests of the web tool against the settings code of the firmware.</p>
`,headings:[{id:"reading",title:"Reading",level:2},{id:"saving",title:"Saving",level:2},{id:"what-a-save-does",title:"What a save does",level:2},{id:"backups",title:"Backups",level:2},{id:"adding-a-setting",title:"Adding a setting",level:2},{id:"in-the-web-tool",title:"In the web tool",level:2},{id:"tests",title:"Tests",level:2}]};export{e as default};
