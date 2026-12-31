const e={source:"docs/builds/snowmote2.md",route:"builds/snowmote-2",title:"Snowmote 2",group:"Build a remote",description:"Parts, wiring and assembly.",html:`<p>By ZiNc</p>
<p><img src="/docs/images/snowmote2-assembly.jpg" alt="The finished Snowmote 2" loading="lazy"></p>
<h2 id="parts">Parts</h2>
<ul>
<li><a href="https://www.waveshare.com/esp32-s3-touch-amoled-1.43.htm" target="_blank" rel="noopener noreferrer">WaveShare ESP32-S3 1.43in Amoled Display</a></li>
<li><a href="https://www.aliexpress.us/item/3256806823053436.html" target="_blank" rel="noopener noreferrer">PS5 hall joystick</a></li>
<li>Battery
<ul>
<li><a href="https://www.amazon.com/dp/B09DPNCLQZ" target="_blank" rel="noopener noreferrer">1500mAh Lipo battery</a> (this is the one the case is designed for, but others of similar dimensions or smaller will work)</li>
<li><a href="https://www.amazon.com/dp/B088NQBF3V" target="_blank" rel="noopener noreferrer">1.25mm JST connectors</a></li>
</ul>
</li>
<li>Case
<ul>
<li><a href="https://www.printables.com/model/1410737" target="_blank" rel="noopener noreferrer">SnowMote 2 case</a> by ZiNc</li>
<li>2 x M3x5 countersunk screws</li>
<li>2 x <a href="https://www.amazon.com/dp/B0CS6VZYL8" target="_blank" rel="noopener noreferrer">M3xD5xL4 heat set inserts</a></li>
<li>4 x 1.27mm header pins</li>
<li>1 x Pull-up resistor (10k Ohm will do)</li>
</ul>
</li>
</ul>
<h2 id="instructions">Instructions</h2>
<ol>
<li>
<p>Print all required case parts</p>
</li>
<li>
<p>Install heat set inserts into the printed lid piece in the holes facing the floor</p>
</li>
<li>
<p>Solder PS5 joystick according to Snowmote 2 configuration (see following), having all wires terminated with 1.27mm header pins or similar</p>
<ul>
<li>Y AXIS ADC -&gt; IO2</li>
<li>BTN ADC -&gt; IO16</li>
<li>BTN ADC -&gt; 10k-20k Ohm (Pull-Up) -&gt; 3V3</li>
<li>BTN VCC -&gt; 3V3</li>
<li>BTN GND -&gt; GND</li>
</ul>
</li>
<li>
<p>Install prepared PS5 joystick into floor piece, setting it into the receiving seat.</p>
<ul>
<li>Use silicone or glue as you see fit to fix the joystick in place in the floor piece</li>
</ul>
</li>
<li>
<p>Secure WaveShare display into the lid</p>
<ul>
<li>Tackle this however you see fit... but in my experience, sliding it into the FRONT of the lid piece at an angle and slowly working the lid lip over the display in a circular fashion was successful</li>
<li>The display should have just enough room to wiggle around and set the direction once it's been slotted into the lid</li>
</ul>
</li>
</ol>
<p><img src="/docs/images/snowmote2-display.jpg" alt="The display in the lid" loading="lazy"></p>
<ol start="6">
<li>Connect PS5 hall effect joystick to WaveShare display GPIO headers (see image)
<ul>
<li>Run wires from the back of the lid through the front, into the display GPIO headers. This allows the display to sit in the lid</li>
</ul>
</li>
</ol>
<p><img src="/docs/images/snowmote2-pinout.png" alt="The pins of the WaveShare display" loading="lazy">
<img src="/docs/images/snowmote2-wiring.png" alt="The joystick with its wires and the pull-up resistor" loading="lazy">
<img src="/docs/images/snowmote2-battery.jpg" alt="The display in the lid, the battery, and the joystick on the floor piece" loading="lazy"></p>
<ol start="7">
<li>
<p>Connect 1.25mm JST battery to display</p>
<ul>
<li>Install battery and route wires similarly</li>
<li>The battery will sit underneath of the PS5 joystick wires and display</li>
</ul>
</li>
<li>
<p>Snap the floor into the lid piece and organize the wires as you see fit</p>
<ul>
<li>The battery and joystick wires will need to be routed as the case is snapped together</li>
<li>It's never a bad idea to place some insulation between the battery and the GPIO headers on the WaveShare display (Fish paper or otherwise)</li>
</ul>
</li>
<li>
<p>Install the 2 x M3 screws through the floor into the heat set inserts in the lid</p>
</li>
<li>
<p>Install a lanyard and thumb stick cover as you like!</p>
</li>
<li>
<p>You're ready to start <a href="/docs/getting-started/">setting up your Pubmote software</a>!</p>
</li>
</ol>
`,headings:[{id:"parts",title:"Parts",level:2},{id:"instructions",title:"Instructions",level:2}]};export{e as default};
