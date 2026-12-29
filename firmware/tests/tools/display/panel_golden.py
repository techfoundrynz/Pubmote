"""Writes tests/golden/panel.txt: what the C++ display code sends to the panel and touch controller.

Usage: python panel_golden.py

Needs MSVC. The Rust tests only read the file, never this script.
"""
import os
from pathlib import Path
import re
import subprocess
import tempfile

TOOLS = Path(__file__).resolve().parent
ROOT = TOOLS.parents[3]
FIRMWARE = ROOT / "firmware"
MSVC = Path(os.environ.get("PM_MSVC", "C:/Program Files (x86)/Microsoft Visual Studio/2022/BuildTools/VC/Tools/MSVC/14.38.33130"))
KIT = Path("C:/Program Files (x86)/Windows Kits/10")
KIT_VERSION = "10.0.22621.0"


def compiler(*arguments):
    env, include, lib = dict(os.environ), KIT / "Include" / KIT_VERSION, KIT / "Lib" / KIT_VERSION
    env["INCLUDE"] = ";".join(map(str, [MSVC / "include", include / "ucrt", include / "um", include / "shared"]))
    env["LIB"] = ";".join(map(str, [MSVC / "lib/x64", lib / "ucrt/x64", lib / "um/x64"]))
    result = subprocess.run([str(MSVC / "bin/Hostx64/x64/cl.exe"), "/nologo", "/utf-8", "/W0", "/Zc:preprocessor", *arguments],
                            env=env, capture_output=True, text=True, stdin=subprocess.DEVNULL)
    if result.returncode:
        raise SystemExit(result.stdout + result.stderr)


def boards():
    """Every env of platformio.ini with its -D flags."""
    sections, name, key = {}, None, None
    for raw in (ROOT / "platformio.ini").read_text(encoding="utf-8").splitlines():
        line = raw.split(";")[0].rstrip()
        if not line or raw.lstrip().startswith("#"):
            continue
        if line.startswith("["):
            name = line.strip("[]")
            sections[name] = {}
        elif line[0] in " \t":
            sections[name][key] += "\n" + line.strip()
        elif "=" in line:
            key, value = (part.strip() for part in line.split("=", 1))
            sections[name][key] = value

    def get(section, key):
        entry = sections[section]
        if key not in entry:
            return get(entry["extends"], key) if "extends" in entry else ""
        return re.sub(r"\$\{([^}]+)\.([^.}]+)\}", lambda m: get(m[1], m[2]) if m[1] in sections else "", entry[key])

    for section in sections:
        if section.startswith("env:"):
            yield section[4:], re.findall(r"-D\s*(\S+)", get(section, "build_flags"))


def run(board, flags):
    drivers = FIRMWARE / "components"
    display = FIRMWARE / "src/display"
    sources = [TOOLS / "panel_golden.cpp", display / "panel.cpp", display / "display_driver.c",
               *drivers.glob("esp_lcd_*/esp_lcd_*.c"), *display.glob("*/display_driver_*.c")]
    kept = [f for f in flags if re.match(r"(DISP|TP|HOR|VER|PANEL)_", f)]
    amoled = any(f.startswith(("DISP_SH8601", "DISP_CO5300")) for f in kept)
    # As the CMake build: only the driver of this board's panel.
    unused = "gc9a01" if amoled else "sh8601"
    sources = [s for s in sources if unused not in s.name]
    with tempfile.TemporaryDirectory() as directory:
        empty = Path(directory) / "empty"
        names = set()
        for source in [*sources, *display.rglob("*.h"), *drivers.glob("esp_lcd_*/include/*.h")]:
            names |= set(re.findall(r'#\s*include\s*["<]([^">]+)[">]', source.read_text(encoding="utf-8")))
        ours = ("display/", "display_driver", "esp_lcd_sh8601.h", "esp_lcd_gc9a01.h", "gc9a01/", "sh8601/", "remote/display.h",
                "esp_lcd_touch_", "shim.h", "std", "string.h", "assert.h", "st7789/")
        for header in names:
            if not header.startswith(ours):
                (empty / header).parent.mkdir(parents=True, exist_ok=True)
                (empty / header).write_text("")
        settings = empty / "remote"
        settings.mkdir(parents=True, exist_ok=True)
        (settings / "settings_types.h").write_text("typedef int ScreenRotation;\n")
        (empty / "config.h").write_text(
            "#ifndef TP_RST\n#define TP_RST -1\n#endif\n#define I2C_SCL_FREQ_HZ 100000\n"
            "#define TOUCH_ENABLED (TP_CST816S || TP_FT3168 || TP_CST9217)\n")
        includes = [f"/I{p}" for p in [empty, TOOLS, FIRMWARE / "src", display, *drivers.glob("esp_lcd_*/include")]]
        defines = [f"/D{f}" for f in kept] + [f'/DBOARD="{board}"']
        for name, version in (("SH8601", "2,0,1"), ("GC9A01", "2,0,4")):
            for part, value in zip(("MAJOR", "MINOR", "PATCH"), version.split(",")):
                defines.append(f"/DESP_LCD_{name}_VER_{part}={value}")
        objects = []
        for i, source in enumerate(sources):
            objects.append(str(Path(directory) / f"{i}.obj"))
            standard = "/std:c++20" if source.suffix == ".cpp" else "/std:c17"
            compiler("/c", standard, "/FIshim.h", "/FIconfig.h", *includes, *defines, str(source), f"/Fo{objects[-1]}")
        exe = Path(directory) / "golden.exe"
        compiler(*objects, f"/Fe{exe}")
        return subprocess.run([str(exe)], check=True, capture_output=True).stdout.replace(b"\r\n", b"\n")


def main():
    seen, output = set(), b""
    listed = list(boards())
    # No board uses the CST9217, so give one board that controller.
    board, flags = next(b for b in listed if any(f.startswith("DISP_CO5300") for f in b[1]))
    listed.append(("cst9217_test", [f for f in flags if not f.startswith("TP_FT3168")] + ["TP_CST9217=1", "TP_RST=3"]))
    for board, flags in listed:
        if board in seen or not any(f.startswith("DISP_") for f in flags):
            continue
        seen.add(board)
        output += run(board, flags)
    (TOOLS.parents[1] / "golden/panel.txt").write_bytes(output)
    print(len(seen), "boards,", len(output), "bytes")


main()
