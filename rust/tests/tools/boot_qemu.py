#!/usr/bin/env python3
"""Boots a packed firmware in Espressif's QEMU and prints the console. The only boot test without a remote.

  python rust/tests/tools/boot_qemu.py dist/<board>.merged.bin dist/<board>.elf --expect "Init charge driver"

Needs esp-qemu (esp_develop_9.2.2_20260417) as QEMU and Espressif's GDB as GDB, or both in PATH.

QEMU does not emulate everything the firmware needs, so this changes a copy of the image:
- The PLL never reports that it is calibrated. The wait for it is removed.
- The interrupt status registers cannot be read. The firmware gets constants instead, so it calls the
  handler of every peripheral at each interrupt.
GDB sets the bit that allows floating point (CPENABLE), which QEMU starts with as 0 on both cores.

What cannot run:
- LEDs: the RMT peripheral is missing. Build without LED_DATA in platformio.ini (do not commit that).
- Octal PSRAM: QEMU crashes. Use a board with quad PSRAM (avaspark).
- The ADC, the chips on I2C, the panel and the radio. Expect their errors in the log.
"""
import argparse
import hashlib
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import time
from pathlib import Path

APP, APP_SIZE = 0x10000, 0x6F0000
# memw; l32i.n a8,a8,0; l32r a9,<bit>; and a8,a8,a9; beqz a8,<start>; movi.n a10,10
PLL_WAIT = re.compile(rb"(\xc0\x20\x00\x88\x08\x91..\x90\x88\x10)\x16\xe8\xfe(\x0c\xaa)", re.S)
STATUS_REGISTERS = [core + 4 * n for core in (0x600C218C, 0x600C298C) for n in range(4)]
# Unused bytes between the interrupt vectors.
CONSTANTS = 0x403783A0
ESCAPE = re.compile(r"\x1b\[[0-9;]*m")
BOOTLOADER = re.compile(r"(SPIWP|mode:|load:|entry|Build:|I \(\d+\) (boot|esp_image|boot\.esp32s3):)")


def segments(image):
    at = APP + 24
    for _ in range(image[APP + 1]):
        address, size = struct.unpack_from("<II", image, at)
        yield address, at + 8, size
        at += 8 + size


def patch(image):
    app, count = PLL_WAIT.subn(lambda found: found[1] + b"\xf0\x20\x00" + found[2], bytes(image[APP:APP + APP_SIZE]))
    if count != 1:
        sys.exit(f"found the PLL wait loop {count} times instead of once; has esp-hal changed?")
    image[APP:APP + APP_SIZE] = app
    patched = 0
    for address, at, size in segments(image):
        if not 0x40370000 <= address < 0x403E0000:
            continue
        if address <= CONSTANTS < address + size:
            free = at + CONSTANTS - address
            if any(image[free:free + 16]):
                sys.exit("the place for the constants is in use")
            image[free:free + 16] = struct.pack("<4I", 0xFFFFFFFF, 0xFFFFFFFF, 0xFFFFFFFF, 7)
        for word in range(at, at + size, 4):
            register = struct.unpack_from("<I", image, word)[0]
            if register in STATUS_REGISTERS:
                struct.pack_into("<I", image, word, CONSTANTS + 4 * (STATUS_REGISTERS.index(register) % 4))
                patched += 1
    if patched != len(STATUS_REGISTERS):
        sys.exit(f"patched {patched} of {len(STATUS_REGISTERS)} interrupt status registers")
    checksum, end = 0xEF, 0
    for _, at, size in segments(image):
        for byte in image[at:at + size]:
            checksum ^= byte
        end = at + size
    end = APP + (end - APP) // 16 * 16 + 15
    image[end] = checksum
    image[end + 1:end + 33] = hashlib.sha256(image[APP:end + 1]).digest()


def boot(image, elf, qemu, gdb, seconds, work, port):
    flash, log = work / "flash.bin", work / "console.log"
    flash.write_bytes(image)
    commands = [f"target remote 127.0.0.1:{port}"]
    for function in ("pm_hal::esp::boot::start", "esp_hal::system::multi_core::start::start_core1_run"):
        commands += [f"hbreak {function}", "continue", "set $cpenable=1", "delete"]
    commands.append("detach")
    machine = subprocess.Popen(
        [qemu, "-nographic", "-M", "esp32s3", "-m", "8M", "-S", "-gdb", f"tcp:127.0.0.1:{port}", "-monitor", "none",
         "-drive", f"file={flash.as_posix()},if=mtd,format=raw", "-serial", f"file:{log.as_posix()}"],
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, stdin=subprocess.DEVNULL)
    try:
        time.sleep(1)
        subprocess.run([gdb, "-batch", "-nx", *(arg for line in commands for arg in ("-ex", line)), str(elf)],
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, stdin=subprocess.DEVNULL, timeout=60)
        time.sleep(seconds)
        if machine.poll() is not None:
            sys.exit(f"QEMU ended with {machine.returncode}")
    finally:
        machine.kill()
        machine.wait()
    return ESCAPE.sub("", log.read_text(encoding="utf-8", errors="replace").replace("\r", ""))


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("image", type=Path, help="merged.bin from build.py")
    parser.add_argument("elf", type=Path)
    parser.add_argument("--seconds", type=float, default=10, help="how long to run after core 1 started")
    parser.add_argument("--expect", action="append", default=[], help="text that must be in the log; repeatable")
    parser.add_argument("--port", type=int, default=3412, help="local port for GDB")
    parser.add_argument("--flash", type=Path, help="keep the flash content after the run, for check_coredump.py")
    args = parser.parse_args()
    qemu = os.environ.get("QEMU") or shutil.which("qemu-system-xtensa")
    gdb = os.environ.get("GDB") or shutil.which("xtensa-esp32s3-elf-gdb")
    if not qemu or not gdb:
        sys.exit("set QEMU and GDB")
    image = bytearray(args.image.read_bytes())
    patch(image)
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as work:
        log = boot(image, args.elf, qemu, gdb, args.seconds, Path(work), args.port)
        if args.flash:
            shutil.copy(Path(work) / "flash.bin", args.flash)
    lines = [line for line in log.splitlines() if line and not BOOTLOADER.match(line)]
    print("\n".join(lines))
    missing = [text for text in args.expect if text not in log]
    starts = log.count("rst:0x")
    print(f"\n{starts} start(s), {log.count('panicked at')} panic(s)")
    if missing:
        sys.exit("missing in the log: " + ", ".join(missing))
    if starts > 1:
        sys.exit("the firmware restarted")


if __name__ == "__main__":
    main()
