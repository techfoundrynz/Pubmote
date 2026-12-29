"""Run the Lua crate on an emulated ESP32-S3 (Espressif QEMU, no device needed).

Build first, from firmware/crates/firmware, which has the settings for the target:
    cargo build --release --manifest-path ../../tests/tools/lua_xtensa/Cargo.toml
Then: python run.py <liblua_xtensa.a> <toolchain dir> <qemu-system-xtensa>
"""
from pathlib import Path
import re
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from xtensa import Xtensa

DATA = '.data\n.global lines, games\nlines: .incbin "{0}/lines"\n.byte 0\ngames: .incbin "{0}/games"\n.byte 0\n'


def run(lines, games):
    with tempfile.TemporaryDirectory() as directory:
        directory = Path(directory)
        (directory / 'lines').write_bytes(b''.join(lines))
        (directory / 'games').write_bytes(b''.join(games))
        (directory / 'data.s').write_text(DATA.format(directory.as_posix()))
        machine = Xtensa(sys.argv[2], sys.argv[3], directory)
        code, output = machine.run([HERE / 'main.c', directory / 'data.s', sys.argv[1]], timeout=900)
        print('\n'.join(filter(None, output)), flush=True)
        if code:
            sys.exit(f'failed with exit code {code}')


# The emulator has little RAM, so the lines go in parts.
lines = (HERE.parents[1] / 'golden/picolibc.txt').read_bytes().splitlines(keepends=True)
for start in range(0, len(lines), 3000):
    run(lines[start:start + 3000], [])
games = []
for game in sorted((HERE.parents[3] / 'fs/games').glob('*.lua')):
    # Without the pictures: this host does not decode them, and there is no PSRAM.
    source = re.sub(rb"(['\"])[A-Za-z0-9+/=]{200,}\1", b"''", game.read_bytes())
    games += [game.name.encode(), b'\0', source, b'\0']
run([], games)
