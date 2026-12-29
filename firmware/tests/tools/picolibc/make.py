"""Record results of picolibc 1.8.10, the C library of firmware up to 0.12, for the tests of the firmware.

Runs golden.c in Espressif's QEMU on an ESP32-S3, linked with the libc.a and
libm.a of the xtensa-esp-elf toolchain that ESP-IDF 6.1 uses. Needs both tools:
    python make.py <toolchain dir> <qemu-system-xtensa>
"""
from pathlib import Path
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from xtensa import Xtensa

OUT = HERE.parents[1] / 'golden' / 'picolibc.txt'
FUNCTIONS = 'snprintf strtof sinf cosf tanf asinf acosf expf logf log2f log10f sqrtf floorf ceilf atan2f powf fmodf'.split()

with tempfile.TemporaryDirectory() as directory:
    machine = Xtensa(sys.argv[1], sys.argv[2], directory)
    code, output = machine.run([HERE / 'golden.c', machine.picolibc(FUNCTIONS)])
lines = [line for line in output if line[1:2] == '|']
if code or len(lines) < 12000:
    sys.exit(f'exit code {code}, only {len(lines)} lines')
OUT.write_text('\n'.join(lines) + '\n', newline='\n')
print(f'{len(lines)} lines')
