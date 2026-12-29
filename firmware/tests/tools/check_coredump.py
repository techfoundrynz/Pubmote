#!/usr/bin/env python3
"""Opens a core dump of the Rust firmware with Espressif's own tools.

    python firmware/tests/tools/check_coredump.py --elf pubmote.elf --gdb xtensa-esp32s3-elf-gdb

`crates/hal/tests/coredump_format.rs` proves that the code still writes `firmware/tests/golden/base/coredump.bin`.
This script proves that `esp-coredump` and its GDB can read that file: they must accept the checksum and find the
panic reason, both tasks, the registers and the calls that the test put into it.

Needs `pip install esp-coredump`, Espressif's GDB, and any ELF of the Rust firmware. The tools compare the hash of
the ELF, so the script writes the hash of this ELF into its copy of the dump.
"""
import argparse
import hashlib
from pathlib import Path
import struct
import subprocess
import sys
import tempfile

GOLDEN = Path(__file__).resolve().parents[1] / "golden/base/coredump.bin"
TEST_HASH = b"0123456789\0"  # The stacks of the test hold the digits too, but no zero after them.
# What `esp-coredump` must print: the panic, the calls of both tasks, and the memory that the dump holds.
EXPECTED = [
    "Panic reason: LoadProhibited", "exccause       0x1c (LoadProhibitedCause)", "excvaddr       0x10",
    "#0  0x42001111", "#1  0x42001234", "#2  0x42005678", "#3  0x42009abc",
    "#0  0x40378888", "#1  0x42003333", "#2  0x42004444",
    ".coredump.tasks.data 0x3fca0d70 0x290", ".coredump.tasks.data 0x3fca1c70 0x390",
]
# What GDB must print for the registers of both tasks.
REGISTERS = ["pc 0x42001111", "sar 0x11", "a1 0x3fca0e00", "a15 0x100f", "pc 0x40378888", "a1 0x3fca1d00"]


def for_elf(dump, elf):
    """The dump with the hash of another ELF, and a new checksum."""
    length = struct.unpack_from("<I", dump)[0]
    body, checksum = dump[:length - 32], dump[length - 32:length]
    if hashlib.sha256(body).digest() != checksum:
        raise ValueError("the checksum of the golden file is wrong")
    if body.count(TEST_HASH) != 1:
        raise ValueError("the golden file does not have the hash of the test once")
    body = body.replace(TEST_HASH, hashlib.sha256(elf).hexdigest()[:10].encode() + b"\0")
    return body + hashlib.sha256(body).digest()


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--elf", type=Path, required=True)
    parser.add_argument("--gdb", default="xtensa-esp32s3-elf-gdb")
    parser.add_argument("-v", "--verbose", action="store_true", help="print the output of the tool")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="coredump") as directory:
        core, core_elf = Path(directory) / "core.bin", Path(directory) / "core.elf"
        core.write_bytes(for_elf(GOLDEN.read_bytes(), args.elf.read_bytes()))
        done = subprocess.run([
            sys.executable, "-m", "esp_coredump", "--chip", "esp32s3", "info_corefile", "--gdb", args.gdb,
            "--save-core", str(core_elf), "--core", str(core), "--core-format", "raw", str(args.elf),
        ], capture_output=True, text=True)
        # Version 1.18 of the tool prints an empty register list, so ask GDB.
        shown = "info registers pc sar a1 a15"
        gdb = subprocess.run([
            args.gdb, "-batch", "-nx", "-ex", shown, "-ex", "thread 2", "-ex", shown, str(args.elf), str(core_elf),
        ], capture_output=True, text=True)
    if args.verbose or done.returncode or gdb.returncode:
        print(done.stdout + done.stderr + gdb.stdout + gdb.stderr)
    registers = [" ".join(line.split()[:2]) for line in gdb.stdout.splitlines()]
    missing = [text for text in EXPECTED if text not in done.stdout]
    missing += [text for text in REGISTERS if text not in registers]
    if done.returncode or missing:
        sys.exit(f"esp-coredump ended with {done.returncode}, missing: {missing}")
    print("esp-coredump reads the core dump: OK")


if __name__ == "__main__":
    main()
