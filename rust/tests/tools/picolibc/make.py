"""Record results of the C++ firmware's C library (picolibc 1.8.10) for the Rust tests.

Runs golden.c in Espressif's QEMU on an ESP32-S3, linked with the libc.a and
libm.a of the xtensa-esp-elf toolchain that ESP-IDF 6.1 uses. Needs both tools:
    python make.py <toolchain dir> <qemu-system-xtensa>
"""
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
OUT = HERE.parents[1] / 'golden' / 'picolibc.txt'
FUNCTIONS = 'snprintf strtof sinf cosf tanf asinf acosf expf logf log2f log10f sqrtf floorf ceilf atan2f powf fmodf'.split()


def main():
    toolchain, qemu = Path(sys.argv[1]), sys.argv[2]
    tool = lambda name: str(toolchain / 'bin' / f'xtensa-esp32s3-elf-{name}')
    lib = toolchain / 'picolibc/xtensa-esp-elf/lib/esp32s3'
    with tempfile.TemporaryDirectory() as directory:
        pico, elf = str(Path(directory) / 'pico.o'), str(Path(directory) / 'golden.elf')
        # Only the listed functions stay visible, as p_<name>. The program itself
        # uses newlib, whose start code and output work in QEMU.
        subprocess.run([tool('gcc'), '-r', '-nostdlib', '-o', pico] + [f'-Wl,-u,{f}' for f in FUNCTIONS]
                       + ['-Wl,--start-group', str(lib / 'libc.a'), str(lib / 'libm.a'), '-Wl,--end-group'], check=True)
        subprocess.run([tool('objcopy')] + [f'--keep-global-symbol={f}' for f in FUNCTIONS] + [pico], check=True)
        subprocess.run([tool('objcopy')] + [f'--redefine-sym={f}=p_{f}' for f in FUNCTIONS] + [pico], check=True)
        subprocess.run([tool('gcc'), '-O2', '-mlongcalls', str(HERE / 'golden.c'), pico, '-specs=board.elf.specs',
                        '-specs=sys.qemu.specs', '-lm', '-o', elf], check=True)
        run = subprocess.run([qemu, '-M', 'esp32s3', '-kernel', elf, '-semihosting', '-nographic', '-monitor', 'none',
                              '-no-reboot', '-global', 'driver=timer.esp32s3.timg,property=wdt_disable,value=true'], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                             timeout=300)
    lines = [line for line in run.stdout.decode().replace('\r', '').split('\n') if line[1:2] == '|']
    OUT.write_text('\n'.join(lines) + '\n', newline='\n')
    print(f'{len(lines)} lines')


main()
