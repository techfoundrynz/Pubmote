#!/usr/bin/env python3
"""Checks an update over the air from a C++ release to a Rust image, without a remote and without a network.

  python firmware/tests/tools/ota_from_cpp.py <C++ release>.zip firmware/dist/<avaspark image>.bin --image-ref <exe> --settings-ref <exe>

1. The check that the C++ updater makes before it changes the slot (the original ESP-IDF code, image_ref/build.py).
2. A flash as the C++ updater leaves it: bootloader, partition table, games and first slot of the release, settings
   that the original C++ code wrote (settings_ref/build.py), the Rust image in the second slot, and `otadata` with it.
3. Espressif's QEMU starts that flash. The bootloader of the release must load the second slot and the Rust firmware
   must start. It gets as far as the first battery measurement, because QEMU has no ADC, see boot_qemu.py.
4. The C++ code reads the settings again and must find the same. Games, first slot and `otadata` have the same bytes.

A release for the Pingumote works too: a bootloader does not care for which board the program is. The bootloaders from
0.12.0 on switch the flash to quad mode (QIO). QEMU then gives wrong data to a program that reads the flash in this mode, so step 3
ends when the Rust firmware looks for its settings. A real Pingumote reads them.
"""
import argparse
import os
import shutil
import struct
import subprocess
import sys
import tempfile
import zipfile
import zlib
from pathlib import Path

import boot_qemu

SLOT0, SLOT1, SLOT_SIZE = 0x10000, 0x700000, 0x6F0000
NVS, NVS_SIZE, OTADATA, GAMES = 0x9000, 0x5000, 0xE000, 0xDF0000
# Brightness, colour, units, a stick calibration, three boards, and Wi-Fi details. settings_ref uses the pins of the
# Pingumote, so the avaspark image reports them as rejected and takes its own. It does not store that.
SETTINGS = """set nvs bl_level u32 77 0
set nvs theme_color u32 65535 0
set nvs temp_units u32 1 0
set nvs screen_rotation u32 2 0
set nvs wifi_ssid str 12 1
set nvs wifi_password str 20 2
s_restart
s_calibrate 100 3900 2100 25 1.5 1 0
s_pair 3
s_pair 7
s_pair 9
s_active 1
s_imu 1.5 -2 0.25 1 0 1 0"""


def run(program, lines, folder):
    # The program leaves a file in its folder.
    result = subprocess.run([program], input="\n".join(lines) + "\n", capture_output=True, text=True, check=True, cwd=folder)
    return result.stdout.splitlines()


def otadata():
    """`esp_ota_set_boot_partition` for the second slot, on a remote that never had an update."""
    sequence = struct.pack("<I", 2)
    # The CRC of the bootloader starts with 0xffffffff on top of the usual inversion.
    return sequence + b"\xff" * 24 + struct.pack("<I", zlib.crc32(sequence, 0xFFFFFFFF))


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("release", type=Path)
    parser.add_argument("image", type=Path)
    parser.add_argument("--image-ref", required=True, help="image_ref.exe")
    parser.add_argument("--settings-ref", type=lambda path: Path(path).resolve(), required=True, help="settings_ref.exe")
    parser.add_argument("--seconds", type=float, default=12)
    args = parser.parse_args()
    qemu = os.environ.get("QEMU") or shutil.which("qemu-system-xtensa") or sys.exit("set QEMU")
    rust = args.image.read_bytes()

    check = subprocess.run([args.image_ref, str(args.image)], capture_output=True, text=True)
    assert check.stdout.split() == ["0", str(len(rust))], f"the C++ updater refuses the image: {check.stdout}"
    print(f"image accepted, {len(rust)} of {SLOT_SIZE} bytes")

    flash = bytearray(b"\xff" * (16 << 20))
    release = zipfile.ZipFile(args.release)
    for name, address in [("bootloader.bin", 0), ("partitions.bin", 0x8000), ("firmware.bin", SLOT0),
                          ("littlefs.bin", GAMES)]:
        if name in release.namelist():
            data = release.read(name)
            flash[address:address + len(data)] = data
        else:
            print(f"no {name} in this release")
    flash[SLOT1:SLOT1 + len(rust)] = rust
    flash[OTADATA:OTADATA + 32] = otadata()
    boot_qemu.patch(flash, SLOT1)
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        nvs = Path(folder, "nvs.bin").as_posix()
        written = run(args.settings_ref, ["blank", "init", "s_init", *SETTINGS.splitlines(), "s_restart", "save " + nvs],
                      folder)
        # Error code and content of the settings in RAM.
        before = written[-2].split()[0], written[-2].split()[4]
        flash[NVS:NVS + NVS_SIZE] = Path(nvs).read_bytes()

        log = boot_qemu.boot(flash, qemu, args.seconds, Path(folder), 3413, [])
        print("\n".join(log.splitlines()[:60]))
        after = bytearray(Path(folder, "flash.bin").read_bytes())
        # The bootloader of the Pingumote prints to USB, which QEMU does not have. ESP-IDF prints `app_init` in C++ only.
        assert "Loaded app from partition at offset 0x10000" not in log and "app_init:" not in log, "C++ started"
        assert "PUBREMOTE-SETTINGS: Initializing settings" in log, "the Rust firmware did not start"
        quad = b"qio_mode" in release.read("bootloader.bin")
        brightness = "PUBREMOTE-SETTINGS-STORE: Read done, value = 77"
        assert quad or brightness in log, "the Rust firmware did not read the settings"
        for name, start, end in [("otadata", OTADATA, OTADATA + 0x2000), ("the first slot", SLOT0, SLOT1),
                                 ("the games", GAMES, 0xFF0000)]:
            assert flash[start:end] == after[start:end], f"{name} changed"
        changed = sum(a != b for a, b in zip(flash[NVS:NVS + NVS_SIZE], after[NVS:NVS + NVS_SIZE]))
        Path(nvs).write_bytes(after[NVS:NVS + NVS_SIZE])
        answers = run(args.settings_ref, ["blank", "load " + nvs, "s_restart"], folder)
        assert (answers[-1].split()[0], answers[-1].split()[4]) == before, "the settings changed"
    print(f"\nstarted from the second slot; settings, games and first slot are the same ({changed} bytes of NVS differ)")
    if quad:
        print("NOT checked: that Rust reads the settings, because QEMU cannot read in quad mode")


if __name__ == "__main__":
    main()
