#!/usr/bin/env python3
"""Boots a packed firmware in Espressif's QEMU and prints the console. The only boot test without a remote.

  python firmware/tests/tools/boot_qemu.py dist/<board>.merged.bin --send help --expect "Boot complete"

Needs esp-qemu (esp_develop_9.2.2_20260417) as QEMU or in PATH.

QEMU does not emulate everything the firmware needs, so this changes a copy of the image:
- The PLL never reports that it is calibrated. The wait for it is removed.
- The interrupt status registers cannot be read. The firmware gets constants instead, so it calls the
  handler of every peripheral at each interrupt.
The bit that allows floating point (CPENABLE) is 0 on both cores at first, and an interrupt without it is an
error. So this also checks that the firmware sets it in time.

What cannot run:
- LEDs: the RMT peripheral is missing. Build without LED_DATA in platformio.ini (do not commit that).
- Octal PSRAM: QEMU crashes. Use a board with quad PSRAM (avaspark).
- The ADC. The firmware restarts at the first reading ("The ADC does not answer").
- The panel ("no frame within 5 s"), the radio (it waits for ever) and deep sleep ("no wakeup source is enabled").
- The chips on I2C. Expect their errors in the log.
To get further than the ADC, change `hal/src/esp/{adc,lcd}.rs` and `app/src/boot.rs` for the test, and do not commit that.
"""
import argparse
import hashlib
import os
import re
import shutil
import socket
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


def segments(image, app):
    at = app + 24
    for _ in range(image[app + 1]):
        address, size = struct.unpack_from("<II", image, at)
        yield address, at + 8, size
        at += 8 + size


def patch(image, start=APP):
    """Changes the application that starts at this address of the flash."""
    app, count = PLL_WAIT.subn(lambda found: found[1] + b"\xf0\x20\x00" + found[2], bytes(image[start:start + APP_SIZE]))
    if count != 1:
        sys.exit(f"found the PLL wait loop {count} times instead of once; has esp-hal changed?")
    image[start:start + APP_SIZE] = app
    patched = 0
    for address, at, size in segments(image, start):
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
    for _, at, size in segments(image, start):
        for byte in image[at:at + size]:
            checksum ^= byte
        end = at + size
    end = start + (end - start) // 16 * 16 + 15
    image[end] = checksum
    image[end + 1:end + 33] = hashlib.sha256(image[start:end + 1]).digest()


def boot(image, qemu, seconds, work, port, commands):
    flash = work / "flash.bin"
    flash.write_bytes(image)
    machine = subprocess.Popen(
        [qemu, "-nographic", "-M", "esp32s3", "-m", "8M", "-monitor", "none",
         "-drive", f"file={flash.as_posix()},if=mtd,format=raw", "-serial", f"tcp:127.0.0.1:{port},server=on"],
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, stdin=subprocess.DEVNULL)
    log = bytearray()
    try:
        # QEMU starts the machine when the console is connected.
        for _ in range(50):
            try:
                console = socket.create_connection(("127.0.0.1", port), timeout=1)
                break
            except OSError:
                time.sleep(0.1)
        console.settimeout(0.2)
        start = time.monotonic()
        # The commands go out in the last third, one each second.
        times = [(start + seconds * 2 / 3 + n, command) for n, command in enumerate(commands)]
        while time.monotonic() < start + seconds:
            if times and time.monotonic() > times[0][0]:
                # QEMU has no receive timeout, so nothing arrives before 120 bytes. The rest are empty lines.
                console.sendall((times.pop(0)[1] + "\n").encode().ljust(125, b"\n"))
            try:
                data = console.recv(4096)
            except TimeoutError:
                continue
            if not data:
                break
            log += data
        if machine.poll() is not None:
            sys.exit(f"QEMU ended with {machine.returncode}")
    finally:
        machine.kill()
        machine.wait()
    return ESCAPE.sub("", log.decode(errors="replace").replace("\r", ""))


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("image", type=Path, help="merged.bin from build.py")
    parser.add_argument("--seconds", type=float, default=10, help="how long to run")
    parser.add_argument("--send", action="append", default=[], help="a console command; repeatable")
    parser.add_argument("--expect", action="append", default=[], help="text that must be in the log; repeatable")
    parser.add_argument("--port", type=int, default=3412, help="local port for the console")
    parser.add_argument("--flash", type=Path, help="keep the flash content after the run, for check_coredump.py")
    args = parser.parse_args()
    qemu = os.environ.get("QEMU") or shutil.which("qemu-system-xtensa")
    if not qemu:
        sys.exit("set QEMU")
    image = bytearray(args.image.read_bytes())
    patch(image)
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as work:
        log = boot(image, qemu, args.seconds, Path(work), args.port, args.send)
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
