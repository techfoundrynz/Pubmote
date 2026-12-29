#!/usr/bin/env python3
"""Builds the ESP-IDF second-stage bootloaders in `firmware/bootloader` again.

    python firmware/tools/build_bootloader.py --idf <ESP-IDF 6.1.1 checkout>

The bootloader is the only part that needs ESP-IDF, and an update over the air never replaces the one on a
remote. So the results are in the repository, and a normal build of the firmware needs no ESP-IDF. There is one
for each combination of flash mode and console. `boards/<board>.toml` decides which one a board gets.

Needs `cmake`, `ninja` and `xtensa-esp-elf-gcc` of that ESP-IDF version in PATH, and its Python environment
(`--python`, default: the Python that runs this script). The ESP-IDF checkout needs one submodule:

    git submodule update --init components/bootloader/subproject/components/micro-ecc/micro-ecc
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import os
from pathlib import Path
import subprocess
import sys
import tempfile

OUT = Path(__file__).resolve().parents[1] / "bootloader"
# Everything that differs from the defaults of ESP-IDF.
SETTINGS = """
CONFIG_IDF_TARGET="esp32s3"
CONFIG_ESPTOOLPY_FLASHSIZE_16MB=y
CONFIG_ESPTOOLPY_FLASHFREQ_80M=y
CONFIG_BOOTLOADER_COMPILER_OPTIMIZATION_PERF=y
"""
FLASH = {"dio": "CONFIG_ESPTOOLPY_FLASHMODE_DIO=y", "qio": "CONFIG_ESPTOOLPY_FLASHMODE_QIO=y"}
CONSOLE = {"uart": "CONFIG_ESP_CONSOLE_UART_DEFAULT=y", "usb": "CONFIG_ESP_CONSOLE_USB_SERIAL_JTAG=y"}
# The time that goes into the bootloader description, so that the same input gives the same file.
EPOCH = "1767225600"


def build(flash, console, idf, python):
    with tempfile.TemporaryDirectory(prefix="bootloader") as work:
        work = Path(work)
        config, output = work / "sdkconfig", work / "build"
        config.write_text(f"{SETTINGS}{FLASH[flash]}\n{CONSOLE[console]}\n", encoding="utf-8")
        env = {**os.environ, "IDF_PATH": idf.as_posix(), "SOURCE_DATE_EPOCH": EPOCH, "PYTHONDONTWRITEBYTECODE": "1",
               "IDF_SKIP_CHECK_SUBMODULES": "1"}  # Else CMake downloads all of them.
        commands = [[
            "cmake", "-G", "Ninja", "-S", str(idf / "components/bootloader/subproject"), "-B", str(output),
            "-DIDF_TARGET=esp32s3", f"-DIDF_PATH={idf.as_posix()}", f"-DSDKCONFIG={config.as_posix()}",
            f"-DPYTHON={python}", "-DPYTHON_DEPS_CHECKED=1",
            f"-DEXTRA_COMPONENT_DIRS={(idf / 'components/bootloader').as_posix()}",
            f"-DPROJECT_SOURCE_DIR={work.as_posix()}", "-DLEGACY_INCLUDE_COMMON_HEADERS=",
        ], ["cmake", "--build", str(output)]]
        for command in commands:
            done = subprocess.run(command, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
            if done.returncode:
                sys.exit(done.stdout)
        return (output / "bootloader.bin").read_bytes()


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--idf", type=Path, default=os.environ.get("IDF_PATH"), help="default: $IDF_PATH")
    parser.add_argument("--python", default=sys.executable)
    parser.add_argument("--check", action="store_true", help="only compare with the files in the repository")
    args = parser.parse_args()
    if not args.idf:
        parser.error("set --idf or IDF_PATH")
    idf, python = Path(args.idf).resolve(), Path(args.python).as_posix()
    variants = [(flash, console) for flash in FLASH for console in CONSOLE]
    with ThreadPoolExecutor() as pool:
        images = list(pool.map(lambda variant: build(*variant, idf, python), variants))
    different = False
    for (flash, console), image in zip(variants, images):
        path = OUT / f"{flash}-{console}.bin"
        same = path.exists() and path.read_bytes() == image
        different |= not same
        print(f"{path.name}: {len(image)} bytes, sha256 {hashlib.sha256(image).hexdigest()[:16]}, {'same' if same else 'new'}")
        if not args.check:
            path.write_bytes(image)
    sys.exit(args.check and different)


if __name__ == "__main__":
    main()
