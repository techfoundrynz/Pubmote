const e={source:"docs/releases.md",route:"releases",title:"Releases",group:"For developers",description:"Publish a version, and what an update replaces.",html:`<ul>
<li><a href="#make-a-release">Make a release</a></li>
<li><a href="#nightly-builds">Nightly builds</a></li>
<li><a href="#builds-of-a-pull-request">Builds of a pull request</a></li>
<li><a href="#files">Files</a></li>
<li><a href="#who-reads-the-file-names">Who reads the file names</a></li>
<li><a href="#what-an-update-does-not-replace">What an update does not replace</a></li>
</ul>
<p>The boards of a release are those with <code>release = true</code> in <code>firmware/boards/&lt;board&gt;.toml</code>:</p>
<pre><code class="language-sh">python firmware/tools/boards.py              # the boards of a release
python firmware/tools/boards.py --version    # the version
</code></pre>
<h2 id="make-a-release">Make a release</h2>
<ol>
<li>Do the <a href="/docs/hardware-tests/">hardware tests</a> if start, power, radio or control changed.</li>
<li>Change <code>firmware/VERSION</code>, for example to <code>0.13.1</code>. It has three numbers and nothing else. Remotes compare them,
so a version can never get lower.</li>
<li>Bring the change to <code>master</code>. The version must change in the last commit of the push, because the workflow only
compares that commit with its parent. A merged pull request is fine.</li>
</ol>
<p>The workflow <strong>Publish Release</strong> (<code>release.yml</code>) then does the rest:</p>
<ol>
<li>It builds an image for each board of a release, with the variant <code>release</code>.</li>
<li>It makes the tag <code>v&lt;version&gt;</code> and a GitHub release with notes and the <a href="#files">files</a> of all boards. If one board
does not build, there is no release.</li>
<li>It builds the browser simulator for the tag. <strong>Publish simulator previews</strong> then puts it at
<code>https://pubmote.com/simulator/releases/v&lt;version&gt;/</code>.</li>
</ol>
<p><strong>The release is a prerelease at first.</strong> Remotes offer it on the Update page with &quot;(Prerelease)&quot;, and the web tool
marks it too. When it has proved good, edit it on GitHub: remove &quot;pre-release&quot; and set it as the latest release. Now
it is the stable version for everybody.</p>
<p>You can also start the workflow by hand. <code>force_run</code> releases without a change of the version, for example after a
failed run. <code>custom_version</code> sets another tag. It does not change the version in the firmware or in the file names,
so avoid it for a normal release.</p>
<h2 id="nightly-builds">Nightly builds</h2>
<p>The workflow <strong>Nightly Builds</strong> runs each night at 23:30 UTC, if <code>master</code> has changed since the last one. It builds
the boards of a release with the variant <code>nightly</code>, deletes the old release <code>nightly</code> and makes a new one. A failed
build leaves the old one in place.</p>
<p>Nightly builds are in the web tool. Remotes do not offer them.</p>
<h2 id="builds-of-a-pull-request">Builds of a pull request</h2>
<p><strong>Firmware CI</strong> builds every board for each pull request that changes the firmware. The images are artifacts of the
run for 14 days, with the variant <code>ci</code>.</p>
<p>A comment <code>/build &lt;board&gt;</code> in a pull request starts <strong>PR Build Request</strong>, which answers with a link to an image of
the variant <code>qa</code>. <strong>Today it builds the default branch, not the pull request.</strong> Use the artifacts of Firmware CI to
test a change.</p>
<h2 id="files">Files</h2>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>File</th>
<th>In</th>
<th>Content</th>
</tr>
</thead>
<tbody>
<tr>
<td><code>&lt;board&gt;-v&lt;version&gt;.release.zip</code></td>
<td>release</td>
<td>Everything that the web tool writes</td>
</tr>
<tr>
<td><code>&lt;board&gt;-v&lt;version&gt;.release.bin</code></td>
<td>release</td>
<td>The application, for updates over the air</td>
</tr>
<tr>
<td><code>&lt;board&gt;-v&lt;version&gt;.release.elf</code></td>
<td>release</td>
<td>Names and lines of the code, to read <a href="/docs/development/#crashes">crashes</a></td>
</tr>
<tr>
<td><code>&lt;board&gt;-v&lt;version&gt;.nightly.zip</code>, <code>.nightly.bin</code></td>
<td>nightly</td>
<td>The same as above. The <code>.elf</code> is only in the <code>.zip</code></td>
</tr>
</tbody>
</table></div>
<p>The <code>.zip</code> contains:</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>File</th>
<th>Written to</th>
</tr>
</thead>
<tbody>
<tr>
<td><code>bootloader.bin</code></td>
<td><code>0x0</code></td>
</tr>
<tr>
<td><code>partitions.bin</code></td>
<td><code>0x8000</code></td>
</tr>
<tr>
<td><code>firmware.bin</code></td>
<td><code>0x10000</code>. The same as the <code>.bin</code> next to the <code>.zip</code></td>
</tr>
<tr>
<td><code>littlefs.bin</code></td>
<td>The partition <code>littlefs</code>: the games</td>
</tr>
<tr>
<td><code>firmware.elf</code></td>
<td>Not written. The web tool uses it to decode a backtrace</td>
</tr>
</tbody>
</table></div>
<h2 id="who-reads-the-file-names">Who reads the file names</h2>
<p><strong>Do not change the names.</strong> Remotes that people already have find their update with them:</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Reader</th>
<th>How it finds a file</th>
</tr>
</thead>
<tbody>
<tr>
<td>Update server (<code>api/src/ota.ts</code>)</td>
<td>The name starts with <code>&lt;board&gt;-</code> and ends with <code>.bin</code> (updates), <code>.zip</code> (web tool) or <code>.elf</code> (crashes). It takes the first match</td>
</tr>
<tr>
<td>Remotes (<code>firmware/crates/core/src/update.rs</code>)</td>
<td>Ask the server with the name of their board. They only accept an address of a release of this repository that ends with <code>.bin</code></td>
</tr>
<tr>
<td>Web tool (<code>firmware_tool</code>)</td>
<td>Gets the list from the server. In the <code>.zip</code>, it looks for the names of the table above</td>
</tr>
</tbody>
</table></div>
<p>This leads to three rules:</p>
<ul>
<li><strong>Never publish a <code>.merged.bin</code>.</strong> It also starts with the board and ends with <code>.bin</code>, so a remote could take it
for the application.</li>
<li><strong>Never rename a board</strong> that has a release.</li>
<li><strong>No board name may be the start of another one followed by <code>-</code>.</strong> A test checks this.</li>
</ul>
<p>The server looks at the latest stable release and at the two newest releases of any kind. It keeps the answer for
one minute, so a new release can take that long to appear. <a href="/docs/ota/">Updates over the air</a> describes the server.</p>
<h2 id="what-an-update-does-not-replace">What an update does not replace</h2>
<p>An update over the air writes only the application. Bootloader, partition table, settings and games stay. So:</p>
<ul>
<li>The firmware must start from the bootloaders of all older releases, and <code>firmware/partitions.csv</code> cannot change.</li>
<li>It must read the settings of all older versions.</li>
<li>A new application counts as good at once. If it does not start, the remote does not go back by itself. Only USB
helps then. This is why a release starts as a prerelease.</li>
</ul>
<p>The web tool writes bootloader, partition table and games too.</p>
`,headings:[{id:"make-a-release",title:"Make a release",level:2},{id:"nightly-builds",title:"Nightly builds",level:2},{id:"builds-of-a-pull-request",title:"Builds of a pull request",level:2},{id:"files",title:"Files",level:2},{id:"who-reads-the-file-names",title:"Who reads the file names",level:2},{id:"what-an-update-does-not-replace",title:"What an update does not replace",level:2}]};export{e as default};
