#!/usr/bin/env python3
"""Checks an update over the air from firmware up to 0.12 to this one, without a remote and without a network.

That firmware was written in C++ with ESP-IDF, and remotes in the field still update from it.

  python firmware/tests/tools/ota_from_cpp.py <release up to 0.12>.zip firmware/dist/<avaspark image>.bin --image-ref <exe>

1. The check that the old updater makes before it changes the slot (the original ESP-IDF code, image_ref/build.py).
2. A flash as the old updater leaves it: bootloader, partition table, games and first slot of the release, settings
   that the old firmware wrote, the new image in the second slot, and `otadata` with it.
3. Espressif's QEMU starts that flash. The bootloader of the release must load the second slot and the new firmware
   must start. It gets as far as the first battery measurement, because QEMU has no ADC, see boot_qemu.py.
4. Settings, games, first slot and `otadata` must have the same bytes as before, so the old firmware can start again.

A release for the Pingumote works too: a bootloader does not care for which board the program is. The bootloaders
from 0.12.0 on switch the flash to quad mode (QIO). QEMU then gives wrong data to a program that reads the flash in
this mode, so step 3 ends when the new firmware looks for its settings. A real Pingumote reads them.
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
# Settings that firmware 0.12.1 wrote: brightness 77, colour, units, rotation, a stick calibration, three
# boards, and Wi-Fi details (made up). They have the pins of the Pingumote, so the avaspark image reports them as
# rejected and takes its own. It does not store that.
SETTINGS = Path(__file__).resolve().parents[1] / "golden/ota/cpp_settings.bin"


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
    parser.add_argument("--seconds", type=float, default=12)
    args = parser.parse_args()
    qemu = os.environ.get("QEMU") or shutil.which("qemu-system-xtensa") or sys.exit("set QEMU")
    rust = args.image.read_bytes()

    check = subprocess.run([args.image_ref, str(args.image)], capture_output=True, text=True)
    assert check.stdout.split() == ["0", str(len(rust))], f"the old updater refuses the image: {check.stdout}"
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
        flash[NVS:NVS + NVS_SIZE] = SETTINGS.read_bytes()
        log = boot_qemu.boot(flash, qemu, args.seconds, Path(folder), 3413, [])
        print("\n".join(log.splitlines()[:60]))
        after = bytearray(Path(folder, "flash.bin").read_bytes())
        # The bootloader of the Pingumote prints to USB, which QEMU does not have. Only the old firmware prints
        # `app_init`.
        assert "Loaded app from partition at offset 0x10000" not in log and "app_init:" not in log, "the old firmware started"
        assert "PUBREMOTE-SETTINGS: Initializing settings" in log, "the new firmware did not start"
        quad = b"qio_mode" in release.read("bootloader.bin")
        brightness = "PUBREMOTE-SETTINGS-STORE: Read done, value = 77"
        assert quad or brightness in log, "the new firmware did not read the settings"
        for name, start, end in [("the settings", NVS, NVS + NVS_SIZE), ("otadata", OTADATA, OTADATA + 0x2000), ("the first slot", SLOT0, SLOT1),
                                 ("the games", GAMES, 0xFF0000)]:
            assert flash[start:end] == after[start:end], f"{name} changed"
    print("\nstarted from the second slot; settings, games and first slot are the same")
    if quad:
        print("NOT checked: that the new firmware reads the settings, because QEMU cannot read in quad mode")


if __name__ == "__main__":
    main()
