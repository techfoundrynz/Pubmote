const e={source:"docs/ota.md",route:"ota",title:"Updates over the air",group:"For developers",description:"How a remote finds, loads and checks an update.",html:`<p>How a remote finds, loads and installs a new version, and the server behind it. How to publish a version is in
<a href="/docs/releases/">Releases</a>.</p>
<ul>
<li><a href="#on-the-remote">On the remote</a></li>
<li><a href="#the-server">The server</a></li>
<li><a href="#limits-against-abuse">Limits against abuse</a></li>
<li><a href="#deploying-the-server">Deploying the server</a></li>
<li><a href="#not-there-yet-signed-firmware">Not there yet: signed firmware</a></li>
</ul>
<h2 id="on-the-remote">On the remote</h2>
<p>Open <strong>Menu &gt; About &gt; Check for updates</strong>. The remote ends its link to the board, because Wi-Fi needs the radio, and
brings it back when you leave the page.</p>
<ol>
<li><strong>Next</strong> connects to the saved Wi-Fi network. If there is none, <strong>Set up Wi-Fi</strong> opens the
<a href="/docs/wifi/">Wi-Fi menu</a>.</li>
<li>The remote asks <code>https://api.pubmote.com</code> for the releases of its board.</li>
<li>You choose between the stable version and the prerelease. Each shows only if it is newer than the one you have.
Nightly builds are not offered.</li>
<li>The remote loads the image straight from GitHub into the part of the flash that is not in use, and checks it.</li>
<li>Only then does it choose the new part for the next start. After any error, or if you go back before that, the old
version stays.</li>
<li><strong>Reboot</strong> starts the new version.</li>
</ol>
<p>A download that breaks off fails and is not tried again by itself. Settings, pairing and games stay. Bootloader and
partition table do too, see <a href="/docs/releases/#what-an-update-does-not-replace">What an update does not replace</a>.</p>
<p>Updates work in both directions between firmware 0.12 and newer versions. A remote never offers an older one, but
the web tool can write it over USB.</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Part</th>
<th>File in <code>firmware/crates</code></th>
</tr>
</thead>
<tbody>
<tr>
<td>Page and its steps</td>
<td><code>screens/src/screens/update_screen.rs</code></td>
</tr>
<tr>
<td>Release list, download, redirects</td>
<td><code>net/src/update.rs</code>, <code>net/src/http.rs</code>, <code>net/src/tls</code></td>
</tr>
<tr>
<td>Rules: allowed addresses, versions, progress</td>
<td><code>core/src/update.rs</code></td>
</tr>
<tr>
<td>Writing and checking the image</td>
<td><code>storage/src/ota.rs</code></td>
</tr>
</tbody>
</table></div>
<p><strong>Memory.</strong> The release list must be shorter than 2 KB. HTTP reads 1 KB at a time for the list and 4 KB for the
image. TLS runs in a thread with 64 KB of stack in PSRAM, which exists only during an update.</p>
<p><strong>Certificates.</strong> Each server must have a valid certificate from an authority that Mozilla trusts, also after a
redirect. The roots are in the firmware. We do not pin the certificate of a server, because it changes often. Dates
are not checked, because the remote has no clock. A redirect to plain HTTP is refused.</p>
<p><strong>Tests</strong>: <code>cargo test -p pm-net</code> in <code>firmware</code>. <code>firmware/tests/tools/ota_from_cpp.py</code> runs real updates from and
to older releases in an emulator.</p>
<h2 id="the-server">The server</h2>
<p>A Cloudflare Worker in <code>api/</code>. It reads the releases from GitHub with a token that only the Worker has, and keeps
the answer for 60 seconds for all boards. So a new release can take a minute to appear.</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Request</th>
<th>Answer</th>
</tr>
</thead>
<tbody>
<tr>
<td><code>GET /ota/v1/releases?board=&lt;board&gt;</code></td>
<td>For remotes: <code>stable</code>, <code>prerelease</code> and <code>nightly</code>, each <code>null</code> or <code>{ &quot;tag&quot;: &quot;...&quot;, &quot;url&quot;: &quot;https://...&quot; }</code></td>
</tr>
<tr>
<td><code>GET /ota/v1/releases?format=web</code></td>
<td>For the web tool: the same three with all boards, dates and the <code>.zip</code> of each</td>
</tr>
<tr>
<td><code>GET /ota/v1/download?tag=&lt;tag&gt;&amp;asset=&lt;file&gt;</code></td>
<td>A <code>.zip</code> or <code>.elf</code> of a release. Browsers cannot load these from GitHub themselves</td>
</tr>
<tr>
<td><code>GET /ota/v1/symbols?tag=&lt;tag&gt;&amp;board=&lt;board&gt;</code></td>
<td>Where the <code>.elf</code> of exactly this version and board is, also for old releases. 404 if there is none</td>
</tr>
<tr>
<td><code>GET /float-accessories/v1/releases</code></td>
<td>For the web tool: the <a href="https://github.com/techfoundrynz/express_accessories/releases" target="_blank" rel="noopener noreferrer">Float Accessories</a> versions</td>
</tr>
</tbody>
</table></div>
<ul>
<li><strong>Stable</strong> is the latest release on GitHub. <strong>Prerelease</strong> and <strong>nightly</strong> come from the two newest releases.</li>
<li>A file belongs to a board if its name starts with <code>&lt;board&gt;-</code>. Remotes get the <code>.bin</code>, the web tool the <code>.zip</code>.</li>
<li><strong>Do not change the answer for remotes.</strong> All remotes that are out there read it.</li>
<li><strong>Float Accessories</strong> come from the releases of <code>techfoundrynz/express_accessories</code>, so a new version needs no commit
here. Drafts, other packages of that repository and releases without the package for all chips are left out. The
browser downloads the files from GitHub itself. <code>variants</code> has only the package for all chips, as older web tools
offer everything in it. The packages for a single chip are in <code>chips</code>.</li>
</ul>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Status</th>
<th>Meaning</th>
</tr>
</thead>
<tbody>
<tr>
<td>400</td>
<td>Wrong question</td>
</tr>
<tr>
<td>404</td>
<td>No such file or symbols</td>
</tr>
<tr>
<td>429</td>
<td>Too many requests</td>
</tr>
<tr>
<td>502</td>
<td>GitHub does not answer, or not as expected</td>
</tr>
<tr>
<td>503</td>
<td>The token is missing</td>
</tr>
</tbody>
</table></div>
<h2 id="limits-against-abuse">Limits against abuse</h2>
<p>The server is public, as the files on GitHub are.</p>
<ul>
<li>60 requests per minute from one address, at each location of Cloudflare. After that it answers 429 with
<code>Retry-After: 60</code>. This is a rough limit and does not identify devices.</li>
<li>It only hands out files of releases of this repository. The address must be a plain HTTPS address on GitHub, and
fit the file.</li>
<li>The remote checks this again: only <code>.bin</code> files of releases of this repository can start an update.</li>
</ul>
<h2 id="deploying-the-server">Deploying the server</h2>
<p>The workflow <strong>Cloudflare Worker</strong> checks types, style, tests and the build for each pull request that changes
<code>api/</code>. On <code>master</code> it also deploys. It needs three secrets of the repository:</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Secret</th>
<th>For</th>
</tr>
</thead>
<tbody>
<tr>
<td><code>RELEASES_AUTH_TOKEN</code></td>
<td>Reading the releases on GitHub. The workflow copies it into the Worker</td>
</tr>
<tr>
<td><code>CLOUDFLARE_API_TOKEN</code>, <code>CLOUDFLARE_ACCOUNT_ID</code></td>
<td>Deploying</td>
</tr>
</tbody>
</table></div>
<p>After a deployment, ask for the release list of a board to see that it works.</p>
<blockquote>
<p><strong>Warning</strong><br>
Firmware before 0.9.14 asks GitHub itself, with a token of its own. If that token is revoked, these remotes find no updates any
more and need USB.</p>
</blockquote>
<p>By hand, in <code>api</code>: <code>pnpm exec wrangler secret put RELEASES_AUTH_TOKEN</code>, then <code>pnpm run deploy</code>.</p>
<p>To develop, run <code>pnpm run dev</code> in <code>api</code>, and start the web tool with <code>VITE_API_BASE_URL=http://127.0.0.1:8787</code>.
Tests: <code>pnpm test</code> and <code>pnpm run typecheck</code>. A firmware for another server is built with <code>API_BASE_URL=&lt;address&gt;</code> in
the environment.</p>
<h2 id="not-there-yet-signed-firmware">Not there yet: signed firmware</h2>
<p>The remote trusts HTTPS and the address, but does not check a signature. Whoever can publish a release here can
update all remotes.</p>
<p>ESP-IDF knows
<a href="https://docs.espressif.com/projects/esp-idf/en/v5.5/esp32s3/security/secure-boot-v2.html#signed-app-verification-without-hardware-secure-boot" target="_blank" rel="noopener noreferrer">signed images without Secure Boot</a>,
which would fit. It needs:</p>
<ul>
<li>a key for the release workflow, with a backup. If it is lost, no remote can be updated over the air any more.</li>
<li>a check of the signature in <code>storage/src/ota.rs</code>.</li>
<li>a release that is tested on remotes: signed images install, changed or unsigned ones do not, and USB still works.</li>
</ul>
<p>A remote that checks signatures cannot go back to an unsigned version over the air. Do not mix this with hardware
Secure Boot, which burns fuses and cannot be undone.</p>
`,headings:[{id:"on-the-remote",title:"On the remote",level:2},{id:"the-server",title:"The server",level:2},{id:"limits-against-abuse",title:"Limits against abuse",level:2},{id:"deploying-the-server",title:"Deploying the server",level:2},{id:"not-there-yet-signed-firmware",title:"Not there yet: signed firmware",level:2}]};export{e as default};
