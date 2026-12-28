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


def host(name, sources, includes, *flags, runs=((),)):
    """Compiles with MSVC, runs the program once per item of `runs` and stores the output."""
    inc, lib = KIT / "Include" / KIT_VERSION, KIT / "Lib" / KIT_VERSION
    env = dict(os.environ)
    env["INCLUDE"] = ";".join(map(str, [MSVC / "include", inc / "ucrt", inc / "um", inc / "shared"]))
    env["LIB"] = ";".join(map(str, [MSVC / "lib/x64", lib / "ucrt/x64", lib / "um/x64"]))
    with tempfile.TemporaryDirectory() as directory:
        exe = Path(directory) / "golden.exe"
        subprocess.run([str(MSVC / "bin/Hostx64/x64/cl.exe"), "/nologo", "/O2", "/std:c17", "/utf-8", *flags,
                        *(f"/I{i}" for i in includes), *map(str, sources), f"/Fe{exe}", f"/Fo{directory}\\"],
                       check=True, env=env, stdin=subprocess.DEVNULL)
        text = b"".join(subprocess.run([str(exe), *map(str, args)], check=True, capture_output=True).stdout
                        for args in runs).replace(b"\r\n", b"\n")
    GOLDEN.mkdir(parents=True, exist_ok=True)
    (GOLDEN / name).write_bytes(text)
    print(name, len(text), "bytes,", text.count(b"\n"), "lines")


STUBS = TOOLS / "radio_stubs"
INCLUDES = [STUBS, *(MODULES / m / "include" for m in ("protocol", "config", "support", "transport", "settings", "telemetry"))]


def codec():
    host("codec.txt", [TOOLS / "radio_codec_golden.c", MODULES / "protocol/src/protocol.c",
                       MODULES / "support/src/vesc_utils.c", MODULES / "transport/src/comms.c",
                       STUBS / "no_drivers.c"], INCLUDES)


# ESP-IDF headers of the firmware sources. All of them are stubs/sim.h.
IDF_HEADERS = """esp_event.h esp_log.h esp_system.h esp_task_wdt.h esp_wifi.h esp_wifi_types.h esp_timer.h esp_now.h
esp_netif.h nvs.h nvs_flash.h freertos/FreeRTOS.h freertos/task.h freertos/queue.h
freertos/semphr.h build_metadata.h""".split()
SCENARIOS = 26


def timeline():
    """The transmitter, receiver and connection tasks with a simulated board."""
    remote = ["receiver.c", "connection.c", "commands.c", "pairing.c", "time.c"]
    with tempfile.TemporaryDirectory() as directory:
        for header in IDF_HEADERS:
            path = Path(directory) / header
            path.parent.mkdir(exist_ok=True)
            path.write_text('#pragma once\n#include "sim.h"\n')
        # MSVC does not know `= {}` yet, and two files are named stats.c.
        staged = []
        for source, name in [(REMOTE / "transmitter.c", "transmitter.c"), (REMOTE / "stats.c", "stats_lifecycle.c"),
                             (MODULES / "transport/src/espnow.c", "espnow.c")]:
            text = source.read_text(encoding="utf-8")
            assert text.count("= {}") == (name != "stats_lifecycle.c")
            staged.append(Path(directory) / name)
            staged[-1].write_text(text.replace("= {}", "= {0}"), encoding="utf-8")
        host("timeline.txt",
             [TOOLS / "radio_timeline_golden.c", *(REMOTE / f for f in remote), *staged,
              MODULES / "protocol/src/protocol.c", MODULES / "telemetry/src/stats.c",
              MODULES / "settings/src/settings_state.c", MODULES / "transport/src/comms.c"],
             [directory, MODULES / "transport/src", *INCLUDES, REMOTE, ROOT / "firmware/src"],
             "/experimental:c11atomics", "/wd4113", "/wd4133", "/FIstdint.h", "/DI2C_SDA=1", "/DI2C_SCL=2",
             "/DTX_RATE_MS=20", "/DVERSION_MAJOR=1", "/DVERSION_MINOR=2", "/DVERSION_PATCH=3", runs=[(i,) for i in range(SCENARIOS)])


JOBS = {"codec": codec, "timeline": timeline}
for job in sys.argv[1:] or JOBS:
    JOBS[job]()
