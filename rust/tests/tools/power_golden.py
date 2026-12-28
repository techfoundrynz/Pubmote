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


def ulp():
    """The wake button program, put together by ESP-IDF's macro assembler."""
    source = (ROOT / "firmware/src/remote/wake_button_sampler.c").read_text(encoding="utf-8")
    begin = source.index("  const ulp_insn_t program[] = {")
    program = source[begin:source.index("};", begin) + 2]
    components = IDF / "components"
    with tempfile.TemporaryDirectory() as directory:
        for name, text in {
            "wake_ulp_program.inc": program,
            "sdkconfig.h": "#define CONFIG_ULP_COPROC_RESERVE_MEM 512\n#define CONFIG_IDF_TARGET_ESP32S3 1\n",
            "esp_attr.h": "",
            "gcc.h": "#define __attribute__(x)\n",
            "esp_log.h": "#define ESP_LOGE(...) ((void)0)\n#define ESP_LOGW(...) ((void)0)\n",
            "ulp_common.h": "#include <stdint.h>\ntypedef union ulp_insn ulp_insn_t;\nextern uint32_t rtc_slow_memory[128];\n"
                            "#undef RTC_SLOW_MEM\n#define RTC_SLOW_MEM rtc_slow_memory\n",
            "ulp_fsm_common.h": '#include "esp_err.h"\n#define ESP_ERR_ULP_BASE 0x1200\n'
                                + "".join(f"#define ESP_ERR_ULP_{n} {i + 0x1201}\n" for i, n in enumerate(
                                    ["SIZE_TOO_BIG", "INVALID_LOAD_ADDR", "DUPLICATE_LABEL", "UNDEFINED_LABEL",
                                     "BRANCH_OUT_OF_RANGE"])),
        }.items():
            (Path(directory) / name).write_text(text)
        # ulp_macro.c includes headers that define RTC_SLOW_MEM again: use a copy.
        macro = (components / "ulp/ulp_fsm/ulp_macro.c").read_text(encoding="utf-8")
        macro = macro.replace('#include "sdkconfig.h"', '#include "sdkconfig.h"\n#undef RTC_SLOW_MEM\n'
                              '#define RTC_SLOW_MEM rtc_slow_memory\n')
        (Path(directory) / "ulp_macro.c").write_text(macro, encoding="utf-8")
        host("wake_ulp_program.txt", [TOOLS / "ulp_golden.c", Path(directory) / "ulp_macro.c"],
             [directory, components / "ulp/ulp_fsm/include", components / "ulp/ulp_fsm/include/esp32s3",
              components / "esp_common/include", components / "soc/esp32s3/include",
              components / "soc/esp32s3/register", ROOT / "firmware/src"], "/std:c17", "/W0", "/FIgcc.h")
        pads = components / "esp_hal_gpio"
        host("rtc_pads.txt", [TOOLS / "rtc_pads_golden.c", pads / "esp32s3/rtc_io_periph.c"],
             [directory, components / "esp_common/include", pads / "include", pads / "esp32s3/include",
              components / "esp_rom/include", components / "soc/include",
              components / "soc/esp32s3/include", components / "soc/esp32s3/register"], "/std:c17", "/W0", "/FIgcc.h")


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
