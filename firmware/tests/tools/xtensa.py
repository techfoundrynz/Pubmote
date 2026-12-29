"""Compile C code for the ESP32-S3 and run it in Espressif's QEMU.

Used to record golden data with the C library of ESP-IDF 6.1 (picolibc 1.8.10), and to run the Lua crate.
"""
from pathlib import Path
import subprocess


class Xtensa:
    def __init__(self, toolchain, qemu, directory):
        """toolchain: the xtensa-esp-elf folder; directory: for temporary files."""
        self.toolchain, self.qemu, self.directory = Path(toolchain), qemu, Path(directory)

    def tool(self, name):
        return str(self.toolchain / 'bin' / f'xtensa-esp32s3-elf-{name}')

    def picolibc(self, functions):
        """An object file with these picolibc functions, named p_<name>.

        The programs themselves use newlib, whose start code and output work in QEMU.
        """
        pico = str(self.directory / 'pico.o')
        lib = self.toolchain / 'picolibc/xtensa-esp-elf/lib/esp32s3'
        subprocess.run([self.tool('gcc'), '-r', '-nostdlib', '-o', pico] + [f'-Wl,-u,{f}' for f in functions]
                       + ['-Wl,--start-group', str(lib / 'libc.a'), str(lib / 'libm.a'), '-Wl,--end-group'], check=True)
        subprocess.run([self.tool('objcopy')] + [f'--keep-global-symbol={f}' for f in functions] + [pico], check=True)
        subprocess.run([self.tool('objcopy')] + [f'--redefine-sym={f}=p_{f}' for f in functions] + [pico], check=True)
        return pico

    def run(self, inputs, cwd=None, timeout=300):
        """Builds a program from sources, objects and flags. Returns its exit code and output lines."""
        elf = str(self.directory / 'program.elf')
        # The usual linker scripts, with more RAM for data, and with the exception
        # handlers in front because their vectors must be near.
        scripts = self.toolchain / 'xtensa-esp-elf/lib/esp32s3'
        memory = (scripts / 'memory.elf.ld').read_text()
        memory = memory.replace('0x40378000, len = 0x70000', '0x40378000, len = 0x38000')
        memory = memory.replace(': 0x3FCF0000', ': 0x3FCC0000').replace(': 0x10000', ': 0x40000')
        (self.directory / 'memory.ld').write_text(memory)
        app = (scripts / 'app.elf.ld').read_text()
        (self.directory / 'app.ld').write_text(
            app.replace('*(.literal .text .stub', '*sim-vectors.o(.literal .text)\n    *(.literal .text .stub'))
        specs = self.directory / 'own.specs'
        text = (scripts / 'board.elf.specs').read_text()
        folder = self.directory.as_posix()
        specs.write_text(text.replace('%Tmemory.elf.ld %Tapp.elf.ld', f'-T {folder}/memory.ld -T {folder}/app.ld'))
        subprocess.run([self.tool('g++' if any(str(i).endswith('.cpp') for i in inputs) else 'gcc'), '-O2', '-mlongcalls']
                       + [str(i) for i in inputs] + [f'-specs={specs}', '-specs=sys.qemu.specs', '-lm',
                                                    '-Wl,--gc-sections', '-o', elf], check=True)
        run = subprocess.run([self.qemu, '-M', 'esp32s3', '-kernel', elf, '-semihosting', '-nographic', '-monitor', 'none',
                              '-no-reboot', '-global', 'driver=timer.esp32s3.timg,property=wdt_disable,value=true'],
                             cwd=cwd, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                             timeout=timeout)
        return run.returncode, run.stdout.decode().replace('\r', '').split('\n')


# The FPU is off after reset, and picolibc's errno needs a thread pointer.
START = r'''
static inline void start(void) {
  static unsigned long long tls[32];
  __asm__ volatile("wur.threadptr %0" : : "r"(tls));
  __asm__ volatile("wsr.cpenable %0; rsync" : : "r"(1));
}
'''
