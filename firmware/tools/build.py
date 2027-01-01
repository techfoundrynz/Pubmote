#!/usr/bin/env python3
"""Builds the firmware, packs it for the installer and the update, and reports its size.

    python firmware/tools/build.py                                      every release board
    python firmware/tools/build.py pingumote_esp32s3_touch_amoled_132   one board
    python firmware/tools/build.py --all --variant release --out dist
    python firmware/tools/build.py --selftest pingumote_esp32s3_touch_amoled_132

Writes for each board `<board>-v<version>.<variant>.zip` with bootloader.bin, partitions.bin, firmware.bin,
firmware.elf and littlefs.bin, and next to it the `.bin` for an update over the air and the `.elf` for core
dumps. The web installer, the update server and every remote know these names: do not change them.

`docs/development.md` lists the tools that must be installed. Environment:
    PUBMOTE_CARGO      cargo command for the Xtensa toolchain (default `cargo +esp`)
    CARGO_TARGET_DIR   as for cargo
    MKLITTLEFS         path of mklittlefs 3.2.0, if it is not in PATH (scripts/install_game.py reads it)
    API_BASE_URL       server of the updates (default: the public one)
"""
import argparse
from datetime import datetime
import hashlib
import os
from pathlib import Path
import re
import shlex
import shutil
import struct
import subprocess
import sys
import tomllib
import zipfile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(Path(__file__).resolve().parent))
from boards import BOARDS, RELEASE, VERSION, bootloader  # noqa: E402

FIRMWARE = ROOT / "firmware/crates/firmware"
PARTITIONS = ROOT / "firmware/partitions.csv"
FLASH_SIZE = 16 << 20
TYPES = {"app": 0, "data": 1}
SUBTYPES = {
    "app": {"factory": 0, **{f"ota_{i}": 0x10 + i for i in range(16)}},
    "data": {"ota": 0, "phy": 1, "nvs": 2, "coredump": 3, "spiffs": 0x82, "littlefs": 0x83},
}
BOOTLOADER_AT, PARTITION_TABLE_AT = 0, 0x8000


def partitions(text):
    """The rows of a partition CSV as (name, type, subtype, offset, size)."""
    rows = []
    for line in text.splitlines():
        line = line.split("#")[0].strip()
        if line:
            name, kind, subtype, offset, size = [field.strip() for field in line.split(",")][:5]
            rows.append((name, kind, subtype, int(offset, 0), int(size, 0)))
    return rows


def partition_table(rows):
    """`partitions.bin`, as gen_esp32part.py of ESP-IDF writes it."""
    entries = b"".join(
        struct.pack("<2sBBII16sI", b"\xaa\x50", TYPES[kind], SUBTYPES[kind][subtype], offset, size, name.encode(), 0)
        for name, kind, subtype, offset, size in rows)
    entries += b"\xeb\xeb" + b"\xff" * 14 + hashlib.md5(entries).digest()
    return entries.ljust(0xC00, b"\xff")


def merged(parts):
    """One image from (address, data). The gaps are erased flash."""
    image, end = bytearray(b"\xff" * FLASH_SIZE), 0
    for address, data in sorted(parts):
        if address < end or address + len(data) > FLASH_SIZE:
            raise ValueError(f"the part at {address:#x} does not fit")
        end = address + len(data)
        image[address:end] = data
    return bytes(image)


def git_version():
    """The version text in the application description."""
    command = ["git", "-C", str(ROOT), "describe", "--always", "--tags", "--dirty"]
    done = subprocess.run(command, capture_output=True, text=True)
    return done.stdout.strip() or "1"


def local_slint(checkout):
    """Cargo options that take Slint from a folder. Cargo.toml and Cargo.lock keep the released one."""
    crates = {"slint": "api/rs/slint", "slint-build": "api/rs/build"}
    for path in checkout.glob("internal/**/Cargo.toml"):
        crates[tomllib.loads(path.read_text(encoding="utf-8")).get("package", {}).get("name")] = path.parent
    git = tomllib.loads((ROOT / "firmware/Cargo.toml").read_text(encoding="utf-8"))["workspace"]["dependencies"]["slint"]["git"]
    used = set(re.findall(rf'name = "([^"]+)"\nversion = "[^"]+"\nsource = "git\+{re.escape(git)}', (FIRMWARE / "Cargo.lock").read_text()))
    patches = [f'patch."{git}".{name}.path="{(checkout / path).as_posix()}"' for name, path in crates.items() if name in used]
    return [option for patch in patches for option in ("--config", patch)]


def fast_drawing(board):
    """Cargo options for faster drawing code. It is bigger, so it only helps boards that run from PSRAM."""
    if not BOARDS[board]["module"]["code_in_psram"]:
        return []
    return [option for crate in ("i-slint-core", "i-slint-renderer-software", "pm-screens")
            for option in ("--config", f"profile.release.package.{crate}.opt-level=3")]


def compile_elf(board, variant, jobs, selftest=False, slint=None):
    build_id = hashlib.md5(f"{board}_{VERSION}_{datetime.now():%Y%m%d}".encode()).hexdigest()[:8]
    env = {**os.environ, "PUBMOTE_BOARD": board, "RELEASE_VARIANT": variant, "BUILD_ID": build_id,
           "PUBMOTE_GIT_VERSION": git_version()}
    cargo = shlex.split(os.environ.get("PUBMOTE_CARGO", "cargo +esp"))
    # Cargo reads crates/firmware/.cargo/config.toml only when it starts there.
    command = [*cargo, "build", *(local_slint(slint) if slint else ["--locked"]), "--release", *(["-j", str(jobs)] if jobs else []),
               *fast_drawing(board), *(["--features", "selftest"] if selftest else [])]
    lock = (FIRMWARE / "Cargo.lock").read_bytes()
    try:
        subprocess.run(command, cwd=FIRMWARE, env=env, check=True)
    finally:
        if slint:  # Cargo wrote the paths into it.
            (FIRMWARE / "Cargo.lock").write_bytes(lock)
    target = Path(os.environ.get("CARGO_TARGET_DIR", FIRMWARE / "target"))
    return FIRMWARE / target / "xtensa-esp32s3-none-elf/release/pubmote"


def make_image(elf, image):
    """The header says DIO for every board: the ROM starts that way, and the bootloader switches to QIO."""
    subprocess.run([
        sys.executable, "-m", "esptool", "--chip", "esp32s3", "elf2image", "--flash-mode", "dio", "--flash-freq",
        "80m", "--flash-size", "16MB", "--elf-sha256-offset", "0xb0", "-o", str(image), str(elf),
    ], check=True, stdout=subprocess.DEVNULL)


def make_filesystem(image):
    games = sorted((ROOT / "fs/games").glob("*.lua"))
    command = [sys.executable, str(ROOT / "scripts/install_game.py"), "--build-fs", str(image), *map(str, games)]
    subprocess.run(command, check=True)


def package(board, variant, out, jobs, selftest=False, one_file=False, slint=None):
    print(f"== {board}", flush=True)
    rows = partitions(PARTITIONS.read_text(encoding="utf-8"))
    at = {name: (offset, size) for name, _, _, offset, size in rows}
    built = compile_elf(board, variant, jobs, selftest, slint)
    subprocess.run([sys.executable, str(ROOT / "firmware/tools/stack_check.py"), str(built)], check=True)
    parts = built.parent / "package" / board
    parts.mkdir(parents=True, exist_ok=True)
    elf, image, filesystem = parts / "firmware.elf", parts / "firmware.bin", parts / "littlefs.bin"
    shutil.copy(built, elf)
    make_image(elf, image)
    if image.stat().st_size > at["app0"][1]:
        raise RuntimeError(f"{image.stat().st_size} bytes do not fit into the application partition")
    shutil.copy(bootloader(board), parts / "bootloader.bin")
    (parts / "partitions.bin").write_bytes(partition_table(rows))
    make_filesystem(filesystem)

    out.mkdir(parents=True, exist_ok=True)
    name = f"{board}-v{VERSION}.{variant}"
    with zipfile.ZipFile(out / f"{name}.zip", "w", zipfile.ZIP_DEFLATED) as archive:
        for part in ("bootloader.bin", "partitions.bin", "firmware.bin", "firmware.elf", "littlefs.bin"):
            archive.write(parts / part, part)
    shutil.copy(image, out / f"{name}.bin")
    shutil.copy(elf, out / f"{name}.elf")
    if one_file:
        (out / f"{name}.merged.bin").write_bytes(merged([
            (BOOTLOADER_AT, (parts / "bootloader.bin").read_bytes()),
            (PARTITION_TABLE_AT, (parts / "partitions.bin").read_bytes()),
            (at["app0"][0], image.read_bytes()),
            (at["littlefs"][0], filesystem.read_bytes()),
        ]))
    print(f"{name}: image {image.stat().st_size} of {at['app0'][1]} bytes", flush=True)
    subprocess.run([sys.executable, str(ROOT / "firmware/tools/size_report.py"), str(elf)], check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("boards", nargs="*", metavar="board", help=f"one of {', '.join(BOARDS)}")
    parser.add_argument("--all", action="store_true", help="all boards, not only those of a release")
    parser.add_argument("--variant", default=os.environ.get("RELEASE_VARIANT"), help="default: dev")
    parser.add_argument("--selftest", action="store_true",
                        help="the image that checks the hardware (docs/hardware-tests.md), as variant `selftest`")
    parser.add_argument("--merged", action="store_true",
                        help="also write a `.merged.bin` for address 0. It clears the settings. Never publish it: "
                             "the update would take it for the application")
    parser.add_argument("--fps", action="store_true", help="show the frame rate on the screen")
    parser.add_argument("--perf-log", action="store_true", help="write the times of the UI to the log")
    parser.add_argument("--slint", type=Path, metavar="FOLDER", help="build with the Slint in this checkout of our fork")
    parser.add_argument("--out", type=Path, default=ROOT / "firmware/dist", help="default: firmware/dist")
    parser.add_argument("-j", "--jobs", type=int)
    args = parser.parse_args()
    unknown = [board for board in args.boards if board not in BOARDS]
    if unknown:
        parser.error(f"unknown board {unknown[0]}")
    # Never an image for normal use under the name of one.
    variant = "selftest" if args.selftest else args.variant or "dev"
    os.environ.update({name: "1" for name, on in (("PUBMOTE_SHOW_FPS", args.fps), ("PUBMOTE_PERF_LOG", args.perf_log)) if on})
    for board in args.boards or (BOARDS if args.all else RELEASE):
        package(board, variant, args.out.resolve(), args.jobs, args.selftest, args.merged, args.slint and args.slint.resolve())


if __name__ == "__main__":
    main()
