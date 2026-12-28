"""Writes the golden files of the radio area from the C sources.

Usage: python radio_golden.py [codec|timeline ...]

Needs MSVC. The Rust tests only read the files in tests/golden/radio, never
this script.
"""
import os
from pathlib import Path
import subprocess
import sys
import tempfile

TOOLS = Path(__file__).resolve().parent
ROOT = TOOLS.parents[2]
MODULES = ROOT / "firmware/modules"
REMOTE = ROOT / "firmware/src/remote"
GOLDEN = TOOLS.parent / "golden/radio"
MSVC = Path(os.environ.get("PM_MSVC", "C:/Program Files (x86)/Microsoft Visual Studio/2022/BuildTools/VC/Tools/MSVC/14.38.33130"))
KIT = Path("C:/Program Files (x86)/Windows Kits/10")
KIT_VERSION = os.environ.get("PM_KIT", "10.0.22621.0")


def host(name, sources, includes, *flags):
    """Compiles with MSVC, runs the program and stores its output."""
    inc, lib = KIT / "Include" / KIT_VERSION, KIT / "Lib" / KIT_VERSION
    env = dict(os.environ)
    env["INCLUDE"] = ";".join(map(str, [MSVC / "include", inc / "ucrt", inc / "um", inc / "shared"]))
    env["LIB"] = ";".join(map(str, [MSVC / "lib/x64", lib / "ucrt/x64", lib / "um/x64"]))
    with tempfile.TemporaryDirectory() as directory:
        exe = Path(directory) / "golden.exe"
        subprocess.run([str(MSVC / "bin/Hostx64/x64/cl.exe"), "/nologo", "/O2", "/std:c17", "/utf-8", *flags,
                        *(f"/I{i}" for i in includes), *map(str, sources), f"/Fe{exe}", f"/Fo{directory}\\"],
                       check=True, env=env, stdin=subprocess.DEVNULL)
        text = subprocess.run([str(exe)], check=True, capture_output=True).stdout.replace(b"\r\n", b"\n")
    GOLDEN.mkdir(parents=True, exist_ok=True)
    (GOLDEN / name).write_bytes(text)
    print(name, len(text), "bytes,", text.count(b"\n"), "lines")


STUBS = TOOLS / "radio_stubs"
INCLUDES = [STUBS, *(MODULES / m / "include" for m in ("protocol", "config", "support", "transport", "settings", "telemetry"))]


def codec():
    host("codec.txt", [TOOLS / "radio_codec_golden.c", MODULES / "protocol/src/protocol.c",
                       MODULES / "support/src/vesc_utils.c", MODULES / "transport/src/comms.c",
                       STUBS / "no_drivers.c"], INCLUDES)


JOBS = {"codec": codec}
for job in sys.argv[1:] or JOBS:
    JOBS[job]()
