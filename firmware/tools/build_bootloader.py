#!/usr/bin/env python3
"""Builds the ESP-IDF second-stage bootloaders in `firmware/bootloader` again.

    python firmware/tools/build_bootloader.py --idf <ESP-IDF 6.1.1 checkout>

The Rust firmware starts with the same bootloader as the C++ firmware, and an update over the air never
replaces the one on a remote. It is the only part that needs ESP-IDF, and it changes only with the ESP-IDF
version or the boot settings in `sdkconfig.<board>`. So the results are in the repository, and a normal build
of the firmware needs no ESP-IDF.

Needs `cmake`, `ninja` and `xtensa-esp-elf-gcc` of that ESP-IDF version in PATH, and its Python environment
(`--python`, default: the Python that runs this script). The ESP-IDF checkout needs one submodule:

    git submodule update --init components/bootloader/subproject/components/micro-ecc/micro-ecc
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "firmware/bootloader"
MANIFEST = OUT / "manifest.json"
BOARDS = {
    "avaspark_esp32s3_touch_128": "dio-uart.bin",
    "leafblaster_esp32s3_touch_amoled_143_co5300": "dio-usb.bin",
    "leafblaster_esp32s3_touch_amoled_143_sh8601": "dio-usb.bin",
    "pingumote_esp32s3_touch_amoled_132": "qio-usb.bin",
    "waveshare_esp32s3_touch_amoled_206": "dio-usb.bin",
}
# The settings that the bootloader can depend on. A change of a task stack must not ask for a new one.
PREFIXES = ("BOOTLOADER_", "COMPILER_", "EFUSE_", "ESPTOOLPY_", "ESP_CONSOLE_", "ESP_ROM_", "ESP_SYSTEM_", "IDF_",
            "LOG_", "PARTITION_TABLE_", "SECURE_", "SPI_FLASH_")
# The time that goes into the bootloader description, so that the same input gives the same file.
EPOCH = "1767225600"


def config_hash(board):
    """Changes when a setting changes that may change the bootloader."""
    lines = (ROOT / f"sdkconfig.{board}").read_text(encoding="utf-8").splitlines()
    used = sorted(line for line in lines if line.startswith(tuple("CONFIG_" + p for p in PREFIXES)))
    return hashlib.sha256("\n".join(used).encode()).hexdigest()


def bootloader_for(board):
    """The bootloader file of a board. Fails if it no longer fits the settings of the board."""
    entry = json.loads(MANIFEST.read_text())["boards"][board]
    if entry["config"] != config_hash(board):
        raise RuntimeError(f"The boot settings in sdkconfig.{board} changed. Run firmware/tools/build_bootloader.py")
    return OUT / entry["file"]


def build(board, idf, python, work):
    config = work / "sdkconfig"
    shutil.copy(ROOT / f"sdkconfig.{board}", config)  # The build writes to it.
    source, output = idf / "components/bootloader/subproject", work / "build"
    env = {**os.environ, "IDF_PATH": idf.as_posix(), "SOURCE_DATE_EPOCH": EPOCH, "PYTHONDONTWRITEBYTECODE": "1",
           "IDF_SKIP_CHECK_SUBMODULES": "1"}  # Else CMake downloads all of them.
    subprocess.run([
        "cmake", "-G", "Ninja", "-S", str(source), "-B", str(output), "-DIDF_TARGET=esp32s3",
        f"-DIDF_PATH={idf.as_posix()}", f"-DSDKCONFIG={config.as_posix()}", f"-DPYTHON={python}",
        "-DPYTHON_DEPS_CHECKED=1", f"-DEXTRA_COMPONENT_DIRS={(idf / 'components/bootloader').as_posix()}",
        f"-DPROJECT_SOURCE_DIR={work.as_posix()}", "-DLEGACY_INCLUDE_COMMON_HEADERS=",
    ], check=True, env=env)
    subprocess.run(["cmake", "--build", str(output)], check=True, env=env)
    return (output / "bootloader.bin").read_bytes()


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--idf", type=Path, default=os.environ.get("IDF_PATH"), help="default: $IDF_PATH")
    parser.add_argument("--python", default=sys.executable)
    parser.add_argument("--check", action="store_true", help="only compare with the files in the repository")
    args = parser.parse_args()
    if not args.idf:
        parser.error("set --idf or IDF_PATH")
    built = {}
    for board, name in BOARDS.items():
        with tempfile.TemporaryDirectory(prefix="bootloader") as work:
            image = build(board, args.idf.resolve(), Path(args.python).as_posix(), Path(work))
        if built.setdefault(name, image) != image:
            raise RuntimeError(f"{board} needs a bootloader of its own, not {name}")
    for name, image in built.items():
        same = (OUT / name).exists() and (OUT / name).read_bytes() == image
        print(f"{name}: {len(image)} bytes, sha256 {hashlib.sha256(image).hexdigest()[:16]}, {'same' if same else 'new'}")
        if args.check and not same:
            sys.exit(1)
        (OUT / name).write_bytes(image)
    boards = {board: {"file": name, "config": config_hash(board)} for board, name in BOARDS.items()}
    if not args.check:
        MANIFEST.write_bytes((json.dumps({"boards": boards}, indent=2) + "\n").encode())


if __name__ == "__main__":
    main()
