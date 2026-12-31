const e={source:"docs/builds/leaf-blaster.md",route:"builds/leaf-blaster",title:"Leaf Blaster",group:"Build a remote",description:"Parts, wiring and assembly.",html:`<p>By ZiNc</p>
<p><img src="/docs/images/leaf-blaster-assembly.png" alt="The finished Leaf Blaster" loading="lazy"></p>
<h2 id="parts">Parts</h2>
<ul>
<li><a href="https://www.waveshare.com/esp32-s3-touch-amoled-1.43.htm?sku=30106" target="_blank" rel="noopener noreferrer">WaveShare 1.43in Amoled display</a></li>
<li><a href="https://www.aliexpress.us/item/3256806823053436.html" target="_blank" rel="noopener noreferrer">PS5 hall joystick</a></li>
<li>Battery
<ul>
<li><a href="https://www.amazon.com/dp/B09DPNCLQZ" target="_blank" rel="noopener noreferrer">1500mAh Lipo battery</a> (this is the one the case is designed for, but others of similar dimensions or smaller will work)</li>
<li><a href="https://www.amazon.com/dp/B088NQBF3V" target="_blank" rel="noopener noreferrer">1.25mm JST connectors</a></li>
</ul>
</li>
<li>Case
<ul>
<li><a href="https://www.printables.com/model/1265591" target="_blank" rel="noopener noreferrer">ZiNc Leaf Blaster remix case</a> by ZiNc</li>
<li><a href="https://www.printables.com/model/1191785" target="_blank" rel="noopener noreferrer">Leaf Blaster case</a> by Markoblaster</li>
<li>3 x M3x20 countersunk screws</li>
<li>2 x M3x8 cap head screws</li>
<li>5 x <a href="https://www.amazon.com/dp/B0CS6VZYL8" target="_blank" rel="noopener noreferrer">M3xD5xL4 heat set inserts</a></li>
<li>6 x 1.27mm header pins</li>
<li>1 x Pull-up resistor (10k Ohm will do)</li>
</ul>
</li>
</ul>
<h2 id="instructions">Instructions</h2>
<ol>
<li>
<p>Print all required case parts</p>
<ul>
<li>Install 5 x M3 heat set inserts into lid</li>
</ul>
</li>
<li>
<p>Solder PS5 hall effect joystick according to Leaf Blaster configuration (see following), having all wires terminated with 1.27mm header pins</p>
<ul>
<li>Y AXIS ADC -&gt; IO2</li>
<li>BTN ADC -&gt; IO16</li>
<li>BTN ADC -&gt; 10k-20k Ohm (Pull-Up) -&gt; 3V3</li>
<li>BTN VCC -&gt; 3V3</li>
<li>BTN GND -&gt; GND</li>
</ul>
</li>
<li>
<p>If buzzer is desired, terminate buzzer wires with 1.27mm header pins</p>
<ul>
<li>BUZZER ADC -&gt; IO45</li>
<li>BUZZER GND -&gt; GND</li>
</ul>
</li>
<li>
<p>Connect PS5 hall effect joystick to WaveShare display GPIO headers (see image)</p>
</li>
<li>
<p>Connect buzzer to WaveShare display GPIO headers if desired (see image)</p>
</li>
</ol>
<p><img src="/docs/images/leaf-blaster-pinout.png" alt="The pins of the WaveShare display" loading="lazy">
<img src="/docs/images/leaf-blaster-wiring.png" alt="The finished wiring in the case" loading="lazy"></p>
<ol start="6">
<li>Connect 1.25mm JST battery to display</li>
</ol>
<p><img src="/docs/images/leaf-blaster-battery.png" alt="The battery, connected to the display" loading="lazy"></p>
<ol start="7">
<li>
<p>Assemble all parts and screw case together</p>
</li>
<li>
<p>Install a lanyard if you like!</p>
</li>
<li>
<p>You're ready to start <a href="/docs/getting-started/">setting up your Pubmote software</a>!</p>
</li>
</ol>
`,headings:[{id:"parts",title:"Parts",level:2},{id:"instructions",title:"Instructions",level:2}]};export{e as default};
