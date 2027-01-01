const t={source:"docs/raise-to-hbm.md",route:"brightness",title:"Dimming and brightness",group:"Using your remote",description:"Dim the screen, or raise the remote for high brightness.",html:`<p>Both settings are under <strong>Menu &gt; Display</strong>, and you can use them together.</p>
<p><strong>Dimming</strong> saves power on the Stats page while the remote is lowered: to half of your brightness, or to a dark screen.
It needs a motion sensor.</p>
<p><strong>HBM mode</strong> uses the high brightness mode of AMOLED panels, which is brighter than 100%. The panel must have it.</p>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>HBM mode</th>
<th>Stats page, remote raised</th>
<th>Stats page, remote lowered</th>
<th>Other pages</th>
</tr>
</thead>
<tbody>
<tr>
<td>Off</td>
<td>your brightness</td>
<td>your brightness</td>
<td>your brightness</td>
</tr>
<tr>
<td>Raise</td>
<td>HBM</td>
<td>your brightness</td>
<td>your brightness</td>
</tr>
<tr>
<td>Always</td>
<td>HBM</td>
<td>HBM, unless <strong>Dimming</strong> is on</td>
<td>HBM</td>
</tr>
</tbody>
</table></div>
<ul>
<li>The Display page only shows what the remote can do. <strong>Raise</strong> also needs a motion sensor.</li>
<li>Your brightness setting never changes. If you move its slider, <strong>Always</strong> goes off.</li>
<li>During a dialog, a long operation and in pocket mode, nothing is dimmed, and only <strong>Always</strong> gives HBM.</li>
<li>The stats page starts as &quot;lowered&quot;, until the sensor says something else.</li>
<li>Raising the remote also starts the auto-off time again, if the brightness depends on it.</li>
<li>The <a href="/docs/charging/#charge-page">charge page</a> goes dark by itself after 30 seconds, whatever you chose.</li>
</ul>
<h2 id="how-it-knows">How it knows</h2>
<p>The motion sensor is read about 20 times per second. Only the acceleration counts, not the rotation.</p>
<ul>
<li><strong>Raised</strong>: the display points up enough to read it (Z above 0.75 of gravity), and the remote was moved or lowered
in the last 2.5 seconds. So a remote that lies on a table at the start does not count as raised.</li>
<li><strong>Lowered</strong>: Z is below 0.55. Between the two values nothing changes, so it does not flicker.</li>
<li><strong>After 15 seconds</strong> it counts as lowered again. A hand that holds still and a table look the same to the sensor.
Moving or lowering the remote starts it again.</li>
<li><strong>A change applies at once.</strong> For the next 500 ms, the display ignores a change back. After that, the position at
that moment counts.</li>
</ul>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Value</th>
<th>In <code>raise_detector.rs</code></th>
<th></th>
</tr>
</thead>
<tbody>
<tr>
<td>Raised, lowered</td>
<td><code>ENTER_Z</code>, <code>EXIT_Z</code></td>
<td>0.75, 0.55</td>
</tr>
<tr>
<td>Movement that counts</td>
<td><code>PICKUP_RESIDUAL_G</code></td>
<td>0.12 g away from the filtered position</td>
</tr>
<tr>
<td>Filter for the position</td>
<td><code>FILTER_MS</code></td>
<td>150 ms</td>
</tr>
<tr>
<td>Time from movement to raised</td>
<td><code>ARM_MS</code></td>
<td>2.5 s</td>
</tr>
<tr>
<td>Longest time raised</td>
<td><code>MAX_RAISED_MS</code></td>
<td>15 s</td>
</tr>
<tr>
<td>Valid strength of the acceleration</td>
<td><code>MIN_ACCEL_G</code>, <code>MAX_ACCEL_G</code></td>
<td>0.8 to 1.2 g</td>
</tr>
<tr>
<td>Bad readings until it counts as lowered</td>
<td><code>INVALID_MS</code></td>
<td>500 ms</td>
</tr>
<tr>
<td>Gap after which the filter starts again</td>
<td><code>SAMPLE_GAP_MS</code></td>
<td>250 ms</td>
</tr>
</tbody>
</table></div>
<p>The 500 ms for a change back are in <code>brightness_switch.rs</code>. <strong>These values have not been tuned with recordings of
real rides.</strong></p>
<h2 id="in-the-code">In the code</h2>
<div class="doc-table" tabindex="0"><table>
<thead>
<tr>
<th>Part</th>
<th>File in <code>firmware/crates</code></th>
</tr>
</thead>
<tbody>
<tr>
<td>Raised or lowered, change back</td>
<td><code>core/src/imu/raise_detector.rs</code>, <code>core/src/imu/brightness_switch.rs</code></td>
</tr>
<tr>
<td>Movement, for the charge page</td>
<td><code>core/src/imu/movement_detector.rs</code></td>
</tr>
<tr>
<td>Which setting gives which brightness</td>
<td><code>settings/src/dimming.rs</code></td>
</tr>
<tr>
<td>Reading the sensor</td>
<td><code>services/src/imu.rs</code></td>
</tr>
<tr>
<td>Stats page</td>
<td><code>screens/src/screens/stats_screen.rs</code></td>
</tr>
</tbody>
</table></div>
<p>Tests, in <code>firmware</code>:</p>
<pre><code class="language-sh">cargo test -p pm-core --test imu_test
cargo test -p pm-screens --test pose_brightness_test
</code></pre>
<h2 id="tuning-with-recordings">Tuning with recordings</h2>
<ol>
<li>
<p>Set <code>DEBUG_IMU</code> in <code>services/src/imu.rs</code> to <code>true</code>, build and flash. Do not commit that.</p>
</li>
<li>
<p>Save the log to a file. Each reading gives a line: time in ms, acceleration X, Y, Z in g, rotation X, Y, Z in
degrees per second, two flags for valid values, and whether the remote counts as raised.</p>
<pre><code class="language-text">raise_trace,12345,0.0120,-0.0310,0.9980,0.100,0.200,-0.100,1,1,0
</code></pre>
</li>
<li>
<p>Record each of these on its own: raising and lowering with both hands, picking up without turning, reading for
more than 3 seconds, lying on a table, face down, in a pocket, and riding with vibration and turns.</p>
</li>
<li>
<p>Change the constants and run the recording again:</p>
<pre><code class="language-sh">cd firmware
cargo run -p pm-core --example raise_trace_replay -- monitor.log &gt; replay.csv
</code></pre>
<p>The last two columns are the state from the recording and the new one. Split the log at each restart, because the
time must only go up.</p>
</li>
</ol>
`,headings:[{id:"how-it-knows",title:"How it knows",level:2},{id:"in-the-code",title:"In the code",level:2},{id:"tuning-with-recordings",title:"Tuning with recordings",level:2}]};export{t as default};
