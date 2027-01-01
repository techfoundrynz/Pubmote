"""Regenerate the lossless textures in the game packages from the original SVGs.

    python scripts/pack_game_assets.py whack      # the default
    python scripts/pack_game_assets.py garage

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
import re
import sys

from PIL import Image, ImageColor, ImageOps

ROOT = Path(__file__).resolve().parents[1]
START = '-- BEGIN GENERATED ORIGINAL ART'
END = '-- END GENERATED ORIGINAL ART'
GARAGE_START = '-- BEGIN GENERATED ART'
GARAGE_END = '-- END GENERATED ART'


def rasterize(path):
    """Draws the flat pixel art of Garage Rider: closed paths of whole, upright and level steps."""
    source = path.read_text(encoding='utf-8')
    width, height = map(int, re.search(r'viewBox="0 0 (\d+) (\d+)"', source).groups())
    picture = Image.new('RGBA', (width, height))
    paths = re.findall(r'<path fill="(#[0-9a-f]{6})" d="([MHVhvz0-9 -]+)"/>', source)
    if not paths or len(paths) != source.count('<path'):
        raise ValueError(f'{path}: unknown kind of path')
    for color, commands in paths:
        for shape in commands.split('M')[1:]:
            start, *moves = re.findall(r'^\d+ \d+|[HVhv]-?\d+|z', shape)
            x, y = map(int, start.split())
            corner, walls = (x, y), []
            for move in moves:
                old = y
                if move == 'z': x, y = corner
                elif move[0] in 'Hh': x = int(move[1:]) + (x if move[0] == 'h' else 0)
                else: y = int(move[1:]) + (y if move[0] == 'v' else 0)
                walls.append((x, min(old, y), max(old, y)))
            for row in range(height):
                for column in range(width):
                    if sum(at <= column and top <= row < bottom for at, top, bottom in walls) % 2:
                        picture.putpixel((column, row), ImageColor.getrgb(color) + (255,))
    return picture


def garage_art():
    """Riding and jumping, then both to the left, then these four paler for the time after a crash."""
    pictures = [rasterize(ROOT/f'fs/games/assets/garage/{name}.svg') for name in ('mario', 'mario-air')]
    pictures += [ImageOps.mirror(picture) for picture in pictures]
    for picture in pictures[:]:
        paler = picture.copy()
        paler.putalpha(picture.getchannel('A').point(lambda alpha: alpha * 6 // 10))
        pictures.append(paler)
    lines = [GARAGE_START, 'local function load_art()']
    for index, picture in enumerate(pictures):
        data = base64.b64encode(zlib.compress(picture.tobytes(), 9)).decode()
        lines.append(f' game.texture({index},{picture.width},{picture.height},"{data}")')
    return '\n'.join([*lines, 'end', GARAGE_END])


def pack_garage():
    path = ROOT/'fs/games/garage.lua'
    source = path.read_text(encoding='utf-8')
    before, rest = source.split(GARAGE_START)
    path.write_text(before + garage_art() + rest.split(GARAGE_END)[1], encoding='utf-8', newline='\n')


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
    path = ROOT / 'fs/games/whack.lua'
    source = path.read_text()
    if START in source:
        source = source[:source.index(START)] + '\n'.join(lines) + source[source.index(END) + len(END):]
    else:
        header, body = source.split('\n', 1)
        source = header + '\n' + '\n'.join(lines) + '\n' + body
    path.write_text(source, newline='\n')


if __name__ == '__main__':
    {'whack': pack_whack, 'garage': pack_garage}[sys.argv[1] if len(sys.argv) > 1 else 'whack']()
