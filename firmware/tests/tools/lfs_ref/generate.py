"""LittleFS scripts with the answers of the original C library.

usage: generate.py <lfs_ref.exe> <output.txt> [seed] [scripts per kind] [commands per script]
The checked-in file: generate.py lfs_ref.exe ../../golden/littlefs/scripts.txt 1 6 90
It includes changes to mklittlefs.img (disk version 2.0) next to it, which make_image.py made.
Bigger runs: point LFS_SCRIPTS at another output file and run `cargo test -p pm-storage --test fs`.
"""
import random, subprocess, sys
from pathlib import Path

exe, out = sys.argv[1:3]
seed, count, length = [int(a) for a in (sys.argv[3:] + ['1', '6', '90'][len(sys.argv) - 3:])]
r = random.Random(seed)
SIZES = [0, 1, 7, 8, 127, 128, 129, 500, 512, 513, 1000, 4000, 4088, 4095, 4096, 4097, 8192, 9000, 20000]

FOLDERS = ['games', 'games/deep', 'other', 'new', 'games/a', 'games/a/b', 'new/' + 'y' * 100, 'new/z/']
IMAGE_FILES = ['readme.txt', 'games/one.lua', 'games/four.lua', 'other/deep/empty']


def check(paths):
    yield 'used'
    for path in paths:
        yield 'read ' + path
        yield 'time ' + path


def script(kind):
    """Random changes of an empty partition or of the checked-in image."""
    small = kind in ('full', 'full_power', 'image')
    if kind == 'image':
        yield 'load mklittlefs.img'
        yield 'reboot'
        yield from ('ls /', 'ls games', 'ls other/deep')
        yield from check(IMAGE_FILES)
    else:
        yield f'blank {r.randint(4, 40) if small else 512}'
        yield 'format'
        yield 'reboot'
    dirs = ['']
    for name in ('games', 'games/deep', 'other')[:r.randint(0, 3)]:
        yield 'mkdir ' + name
        dirs.append(name + '/')
    many = r.random() < .3
    paths = [r.choice(dirs) + f'f{i}' + r.choice(['', '.lua', 'x' * r.choice([1, 30, 200])])
             for i in range(60 if many else r.choice([2, 5, 12]))]
    if kind == 'image':
        paths[:4] = IMAGE_FILES
        dirs = ['', 'games/', 'other/', 'other/deep/']
    sizes = [s for s in SIZES if s < 600] if many else SIZES + ([] if small else [60000, 131072])
    kept = None
    armed = 0
    for _ in range(length):
        if 'power' in kind and not armed and r.random() < .15:
            armed = r.randint(1, 5)
            yield f'cut {r.randint(0, 25)} {r.choice([0, 1, 16, 64, 127, 128, r.randint(0, 512), r.randint(0, 4096)])}'
        elif armed:
            armed -= 1
            if not armed:
                kept = None
                yield 'reboot'
                yield from ('ls ' + (d or '/') for d in dirs)
                yield from check(r.sample(paths, 2))
        if kind == 'corrupt' and r.random() < .1:
            yield f'poke {r.randint(0, 12 * 4096 - 1)} {r.choice([0, 0xff, r.randint(0, 255)]):x}'
            if r.random() < .5:
                kept = None
                yield 'reboot'
        x, path = r.random(), r.choice(paths)
        if x < .40:
            word = 'write' if r.random() < .6 else 'append'
            yield f'{word} {path} {r.choice(sizes)} {r.randint(0, 9999)} {r.choice([1, 100, 256, 512, 4096])}'
        elif x < .48:
            yield 'rm ' + path
        elif x < .50:
            yield 'rm ' + r.choice(FOLDERS)
        elif x < .56:
            yield f'mv {path} {r.choice(paths)}'
        elif x < .58:
            yield f'mv {r.choice(FOLDERS)} {r.choice(FOLDERS + [path])}'
        elif x < .70:
            yield from check([path])
        elif x < .75:
            yield 'stat ' + r.choice(paths + FOLDERS + ['/', path + '/', 'games/../' + path, './/' + path, '..', path + '/x'])
        elif x < .80:
            yield 'ls ' + (r.choice(dirs) or '/')
        elif x < .82:
            yield 'mkdir ' + r.choice(FOLDERS)
        elif x < .84:
            kept = None
            yield 'reboot'
        elif x < .845:
            kept = None
            yield 'format'
        elif not kept:
            # The original refuses changes of an open file one layer above, so use another name.
            kept = r.choice(dirs) + 'kept'
            yield f'begin {kept} {r.randint(0, 9999)}'
        elif x < .95:
            yield f'chunk {r.choice([1, 256, 300, 4096, 9000])} {r.randint(0, 9999)}'
        elif x < .97:
            yield f'sync {r.randint(0, 9999)}'
        else:
            yield f'end {r.randint(0, 9999)}'
            yield from check([kept])
            kept = None


def upload(name, size, seed):
    """What the game store does with `game begin`, `game chunk` and `game commit`."""
    yield f'begin games/.upload 1'
    for _ in range(size // 1024 + 1):
        yield f'chunk {min(size, 1024)} {seed}'
    yield 'end 2'
    yield 'read games/.upload'
    yield f'mv games/.upload games/{name}.lua'


def interrupted_update():
    """The power fails at every write and erase of an update of an installed game."""
    for ops in range(0, 28):
        yield from ('blank 512', 'format', 'reboot', 'mkdir games')
        yield from upload('first', 5000, 1)
        yield from upload('second', 3000, 2)
        yield f'cut {ops} {r.choice([0, 1, 64, 128, 300, 4000])}'
        yield from upload('first', 6000, 3)
        yield from ('reboot', 'ls games', 'used', 'read games/first.lua', 'read games/second.lua')
        yield from upload('first', 6000, 4)
        yield from ('ls games', 'read games/first.lua', 'reboot', 'ls games')


def worn():
    """More than 512 changes of one directory, so its blocks move."""
    yield from ('blank 24', 'format', 'reboot', 'mkdir games')
    for i in range(max(length, 90) * 10):
        yield f'write games/f{i % 5} {[10, 200, 700, 5000][i % 4]} {i} 512'
    yield from ('used', 'ls games', 'reboot', 'ls games', 'read games/f1')


lines = [*interrupted_update()]
for kind in ('plain', 'full', 'power', 'full_power', 'corrupt', 'image'):
    for _ in range(count):
        lines += script(kind)
lines += worn()
golden = Path(__file__).parents[2] / 'golden/littlefs'
answers = subprocess.run([Path(exe).absolute()], cwd=golden, input='\n'.join(lines) + '\n', capture_output=True, text=True, check=True).stdout
answers = answers.splitlines()
assert len(lines) == len(answers), (len(lines), len(answers))
with open(out, 'w', newline='\n') as f:
    f.writelines(f'{l} => {a}\n' for l, a in zip(lines, answers))
print(len(lines), 'commands,', sum(' -2000 ' in ' ' + a for a in answers), 'failed assertions')
