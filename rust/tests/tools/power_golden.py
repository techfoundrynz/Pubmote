"""Writes the golden files of the power area from the C and C++ sources.

Usage: python power_golden.py [estimator|ulp|pmu ...]

Needs MSVC (host programs), and for `ulp` the ESP-IDF tree and its Xtensa gcc.
The Rust tests only read the files in tests/golden, never this script.
"""
import os
from pathlib import Path
import subprocess
import sys
import tempfile

TOOLS = Path(__file__).resolve().parent
ROOT = TOOLS.parents[2]
GOLDEN = TOOLS.parent / "golden"
MSVC = Path(os.environ.get("PM_MSVC", "C:/Program Files (x86)/Microsoft Visual Studio/2022/BuildTools/VC/Tools/MSVC/14.38.33130"))
KIT = Path("C:/Program Files (x86)/Windows Kits/10")
KIT_VERSION = "10.0.22621.0"
IDF = Path(os.environ.get("PM_IDF", "C:/rp/idf"))
XTENSA = Path(os.environ.get("PM_XTENSA", "C:/rp/tools/tools/xtensa-esp-elf/esp-15.2.0_20251204/xtensa-esp-elf/bin"))
XPOWERS = os.environ.get("PM_XPOWERS")  # .../XPowersLib/src, version 0.3.1


def host(name, sources, includes, *flags):
    """Compiles with MSVC, runs the program and stores its output."""
    env = dict(os.environ)
    inc = KIT / "Include" / KIT_VERSION
    env["INCLUDE"] = ";".join(map(str, [MSVC / "include", inc / "ucrt", inc / "um", inc / "shared"]))
    lib = KIT / "Lib" / KIT_VERSION
    env["LIB"] = ";".join(map(str, [MSVC / "lib/x64", lib / "ucrt/x64", lib / "um/x64"]))
    with tempfile.TemporaryDirectory() as directory:
        exe = Path(directory) / "golden.exe"
        subprocess.run([str(MSVC / "bin/Hostx64/x64/cl.exe"), "/nologo", "/O2", "/utf-8", *flags,
                        *(f"/I{i}" for i in includes), *map(str, sources), f"/Fe{exe}", f"/Fo{directory}\\"],
                       check=True, env=env, stdin=subprocess.DEVNULL)
        text = subprocess.run([str(exe)], check=True, capture_output=True).stdout.replace(b"\r\n", b"\n")
    (GOLDEN / name).write_bytes(text)
    print(name, len(text), "bytes")


def estimator():
    module = ROOT / "firmware/modules/charge_estimator"
    # Xtensa gcc fuses a * b + c into madd.s. These flags make MSVC fuse it too.
    host("charge_estimator.txt", [TOOLS / "charge_estimator_golden.c", module / "src/charge_estimator.c"],
         [module / "include"], "/std:c17", "/fp:contract", "/arch:AVX2")


def pmu():
    """The charger drivers and XPowersLib, unchanged, on a fake I2C bus."""
    charge = ROOT / "firmware/src/charge"
    types = ROOT / "firmware/modules/config/include"
    names = """esp_err.h esp_log.h esp_timer.h config.h remote/i2c.h freertos/FreeRTOS.h driver/gpio.h"""
    with tempfile.TemporaryDirectory() as directory:
        for name in names.split():
            path = Path(directory) / name
            path.parent.mkdir(exist_ok=True)
            path.write_text('#include "pmu_shim.h"\n')
        interface = Path(XPOWERS) / "XPowersLibInterface.cpp"
        for name, driver, flags in [
            ("sy6970", "sy6970", ["/DTRACE_SY6970", "/DCHIP_REG03=0x1A"]),
            ("sy6970_no_dpdm", "sy6970", ["/DTRACE_SY6970", "/DCHIP_REG03=0x1A", "/DSY6970_DPDM_DETECT=0",
                                          "/DSY6970_IR_COMP_MOHM=0", "/DSY6970_IR_COMP_CLAMP_MV=0"]),
            ("axp2101", "axp2101", ["/DCHIP_REG03=0x4A"]),
        ]:
            host(f"pmu_{name}.txt", [TOOLS / "pmu_golden.cpp", charge / driver / f"charge_driver_{driver}.cpp", interface],
                 [directory, TOOLS, charge.parent, charge / driver, types, XPOWERS],
                 "/std:c++20", "/W0", "/FIpmu_shim.h", *flags)


if __name__ == "__main__":
    GOLDEN.mkdir(exist_ok=True)
    for step in sys.argv[1:] or ["estimator", "ulp", "pmu"]:
        globals()[step]()
