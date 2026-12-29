"""Makes the test image with mklittlefs, with the block and page size of scripts/install_game.py.

usage: make_image.py <mklittlefs.exe> <output.img>
"""
import random, subprocess, sys, tempfile
from pathlib import Path

r = random.Random(5)
FILES = {'games/one.lua': 10, 'games/two.lua': 700, 'games/three.lua': 5000, 'games/four.lua': 9000,
         'other/deep/empty': 0, 'other/deep/x': 4096, 'readme.txt': 300}
with tempfile.TemporaryDirectory() as folder:
    for name, size in FILES.items():
        path = Path(folder, name)
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(bytes(r.randrange(256) for _ in range(size)))
    subprocess.run([sys.argv[1], '-c', folder, '-b', '4096', '-p', '256', '-s', str(18 * 4096), sys.argv[2]], check=True)
