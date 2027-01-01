"""Regenerate the lossless textures in the game packages from the original SVGs.

    python scripts/pack_game_assets.py whack      # the default
    python scripts/pack_game_assets.py glide

Development-only dependencies: Pillow, and for Whack Slint viewer 1.18.1.
SLINT_VIEWER is the path of the viewer, if `slint-viewer` is not in PATH.
No SVG decoder is needed on the remote.
"""
import base64
from pathlib import Path
import shutil
import zlib
import subprocess
import os
import sys
import xml.etree.ElementTree as ET

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parents[1]
START = '-- BEGIN GENERATED ORIGINAL ART'
END = '-- END GENERATED ORIGINAL ART'


def write_art(path, lines):
    source = path.read_text(encoding='utf-8')
    if START in source:
        source = source[:source.index(START)] + '\n'.join(lines) + source[source.index(END) + len(END):]
    else:
        header, body = source.split('\n', 1)
        source = header + '\n' + '\n'.join(lines) + '\n' + body
    path.write_text(source, encoding='utf-8', newline='\n')


def rasterize(name, scale, lean=0, colors={}):
    """Draws rects, ellipses and polygons. `lean` moves the top sideways. No pixel is half transparent, which is slow."""
    root = ET.parse(ROOT/f'fs/games/assets/glide/{name}.svg').getroot()
    width, height = map(int, root.get('viewBox').split()[2:])
    fine = scale * 8
    picture = Image.new('RGBA', (round(width * scale) * 8, round(height * scale) * 8))
    draw = ImageDraw.Draw(picture)
    for shape in root:
        kind = shape.tag.split('}')[1]
        fill = colors.get(shape.get('fill'), shape.get('fill'))
        value = lambda key: float(shape.get(key))
        if kind == 'ellipse':
            x, y, rx, ry = map(value, ('cx', 'cy', 'rx', 'ry'))
            x += lean * (height - y)
            draw.ellipse([v * fine for v in (x - rx, y - ry, x + rx, y + ry)], fill=fill)
            continue
        if kind == 'rect':
            x, y, w, h = map(value, ('x', 'y', 'width', 'height'))
            points = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)]
        elif kind == 'polygon':
            points = [tuple(map(float, point.split(','))) for point in shape.get('points').split()]
        else:
            raise ValueError(f'{name}: unknown shape {kind}')
        draw.polygon([((x + lean * (height - y)) * fine, y * fine) for x, y in points], fill=fill)
    picture = picture.resize((picture.width // 8, picture.height // 8), Image.Resampling.BOX)
    picture.putalpha(picture.getchannel('A').point(lambda alpha: 255 if alpha > 127 else 0))
    return picture


def pack_glide():
    blue = {'#a02c5c': '#1f5fa8', '#ee4f86': '#3f9bea', '#ff9dbb': '#a8d8ff', '#57264b': '#23406f'}
    pictures = [rasterize('rider', 1.5), rasterize('rider', 1.5, -.16), rasterize('rider', 1.5, .16),
                rasterize('car', 1.25), rasterize('car', 1.25, colors=blue), rasterize('van', 1.25),
                rasterize('palm', 1.25), rasterize('lamp', 1.25), rasterize('bolt', 1), rasterize('hills', 1)]
    lines = [START, 'local function load_art()']
    for index, picture in enumerate(pictures):
        data = base64.b64encode(zlib.compress(picture.tobytes(), 9)).decode()
        lines.append(f' game.texture({index},{picture.width},{picture.height},"{data}")')
    write_art(ROOT/'fs/games/glide.lua', [*lines, 'end', END])


def pack_whack():
    # Capture opaque scenery patches. This preserves Slint's SVG rasterization
    # and compositing exactly without storing a whole-screen framebuffer.
    patches = ((70,8,6,6),(5,21,18,44),(77,38,17,13),(83.5,18.6,9,17),
               (11.5,64.6,9,17),(79,58,13,21),(24,85,3.5,3),(70,83,3.5,3),
               (23,19,3.5,3),(76,78,3.5,3),(6,64,3.5,3),(9,64,4,5),
               (20,80,4,5),(65,86,4,5),(81,80,4,5))
    display_heights = {240:240,280:456,410:502,466:466}
    viewer = os.environ.get('SLINT_VIEWER') or shutil.which('slint-viewer')
    if not viewer:
        raise SystemExit('Install slint-viewer 1.18.1 and put it into PATH, or set SLINT_VIEWER to its path')
    work = ROOT/'build/game-assets';work.mkdir(parents=True,exist_ok=True)
    # Original scenery geometry remains in Git, not in the firmware source tree.
    revision = 'b6074accb7b432f6a82711d7bfc8f5389e855d76'
    result = subprocess.run(['git', 'show', f'{revision}:firmware/src/slint/ui/whack.slint'],
                            cwd=ROOT, capture_output=True)
    if result.returncode:
        raise RuntimeError(f'Fetch Git history containing {revision} to regenerate artwork')
    original = result.stdout.decode('utf-8')
    start = original.index('component WhackScenery')
    end = original.index('export component WhackScreen', start)
    scenery_source = 'export ' + original[start:end]
    scenery_source = scenery_source.replace('../assets/whack/', (ROOT/'fs/games/assets/whack').as_posix()+'/')
    source = work/'original-scenery.slint'
    source.write_text(scenery_source)
    lines = [START, 'local function load_art()', ' local width=game.screen()']
    for display in (240,280,410,466):
        lines.append((' if' if display==240 else ' elseif')+f' width=={display} then' if display!=466 else ' else')
        height=display_heights[display]
        scene=work/'scenery.slint';png=work/'scenery.png'
        scene.write_text(f'import {{ WhackScenery }} from "{source.as_posix()}"; export component Asset inherits Window {{width:{display}px;height:{height}px;background:#16301c;WhackScenery {{width:100%;height:100%;}}}}')
        subprocess.run([str(viewer),'--screenshot',str(png),str(scene)],check=True,env={**os.environ,'SLINT_BACKEND':'software','SLINT_SCALE_FACTOR':'1'})
        scenery=Image.open(png).convert('RGBA')
        total=0
        for index,(x,y,w,h) in enumerate(patches):
            x,y,w,h=int(x*display/100+.5),int(y*height/100+.5),int(w*display/100+.5),int(h*height/100+.5)
            pixels=scenery.crop((x,y,x+w,y+h));total+=w*h*4
            data = base64.b64encode(zlib.compress(pixels.tobytes(), 9)).decode()
            lines.append(f' game.texture({index},{w},{h},"{data}")')
        assert total<=256*1024
    lines.append(' end')
    lines.extend(['end', END])
    write_art(ROOT / 'fs/games/whack.lua', lines)


if __name__ == '__main__':
    {'whack': pack_whack, 'glide': pack_glide}[sys.argv[1] if len(sys.argv) > 1 else 'whack']()
