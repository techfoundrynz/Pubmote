#!/usr/bin/env python3
"""Makes the golden files of the `input` area from the C++ firmware.

The original sources are built with the firmware's own compiler, flags and C library, and run in
Espressif's QEMU. A PC compiler would not do: GCC for the ESP32-S3 merges `a * b + c` into one
rounded step, and picolibc has its own `powf`.

  XTENSA_BIN  .../xtensa-esp-elf/bin (esp-15.2.0_20251204, as used by ESP-IDF 6.1)
  QEMU        qemu-system-xtensa (esp_develop_9.2.2_20260417)
  SENSORLIB   src folder of lewisxhe/SensorLib 0.5.2
  WORK        folder for temporary files

QEMU's own madd.s is not exact, so rt/fma.inc replaces it. "arithmetic" checks the result.

Usage: gen.py [name ...]
"""
import configparser, os, re, subprocess, sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
SRC = ROOT / "firmware/src"
GOLDEN = HERE.parents[1] / "golden/input"
WORK = Path(os.environ["WORK"])
GCC = os.path.join(os.environ["XTENSA_BIN"], "xtensa-esp32s3-elf-")
# The flags of the real build, without section and warning flags.
FLAGS = ("--specs=picolibc.specs -O2 -mlongcalls -ffunction-sections -fdata-sections -fstrict-volatile-bitfields "
         "-fno-jump-tables -fno-tree-switch-conversion -mdisable-hardware-atomics").split()
# No hardware loops, because rt/fma.inc makes loop bodies longer than they may be.
FLAGS.append("-fno-branch-count-reg")
CFLAGS = ["-std=gnu23", "-fzero-init-padding-bits=all"]
CXXFLAGS = ["-std=gnu++26", "-fno-exceptions", "-fno-rtti", "-fuse-cxa-atexit"]


def cut(path, start, end="\n}\n"):
    """The text from `start` to the first `end` after it."""
    text = (SRC / path).read_text(encoding="utf-8")
    a = text.index(start)
    return text[a:text.index(end, a) + len(end)]


def run(name, sources, include=(), defines=(), inc=None, extra=()):
    work = WORK / name
    work.mkdir(parents=True, exist_ok=True)
    for file, text in (inc or {}).items():
        (work / file).write_text(text, encoding="utf-8")
    objects = []
    includes = [f"-I{p}" for p in (work, HERE / name, HERE / "rt", *include, SRC)]
    for source in [HERE / "rt/start.S", HERE / "rt/rt.c", HERE / "rt/fma.c", *sources]:
        cxx = Path(source).suffix in (".cpp", ".cxx")
        obj, asm = work / (Path(source).name + ".o"), work / (Path(source).name + ".s")
        if Path(source).suffix == ".S":
            asm = source
        else:
            subprocess.run([GCC + ("g++" if cxx else "gcc"), *FLAGS, *(CXXFLAGS if cxx else CFLAGS), *includes,
                            *(f"-D{d}" for d in defines), *(extra if cxx else ()), "-w", "-S", str(source), "-o", str(asm)], check=True)
            asm.write_text('.include "fma.inc"\n' + asm.read_text(encoding="utf-8"), encoding="utf-8")
        subprocess.run([GCC + "gcc", "-mlongcalls", f"-Wa,-I{HERE / 'rt'}", "-c", str(asm), "-o", str(obj)], check=True)
        objects.append(str(obj))
    elf = work / "t.elf"
    subprocess.run([GCC + "g++", *FLAGS, "-nostartfiles", "-Wl,--gc-sections", "-T", str(HERE / "rt/link.ld"), *objects, "-o", str(elf)], check=True)
    result = subprocess.run([os.environ["QEMU"], "-nographic", "-machine", "esp32s3", "-semihosting", "-monitor", "none",
                             "-serial", "null", "-kernel", str(elf)], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE)
    if result.returncode:
        sys.stderr.buffer.write(result.stdout[-2000:])
        raise SystemExit(f"{name}: exit code {result.returncode}")
    GOLDEN.mkdir(parents=True, exist_ok=True)
    (GOLDEN / f"{name}.txt").write_bytes(result.stdout.replace(b"\r\n", b"\n"))
    print(name, len(result.stdout), "bytes")


def body(path):
    """A C source without its includes, to be included in a generator that defines what it needs."""
    return re.sub(r"^#include .*$", "", (ROOT / "firmware" / path).read_text(encoding="utf-8"), flags=re.M)


def board_defines(name):
    """The -D flags of a board in platformio.ini."""
    ini = configparser.ConfigParser(interpolation=None, strict=False, inline_comment_prefixes=(";",))
    ini.read(ROOT / "platformio.ini", encoding="utf-8")

    def flags(section):
        while "build_flags" not in ini[section]:
            section = ini[section]["extends"]
        return re.sub(r"\$\{(.*?)\.build_flags\}", lambda m: flags(m[1]), ini[section]["build_flags"])
    return re.findall(r"-D\s*(\S+)", flags("env:" + name))


def axis():
    run("axis", [HERE / "axis.c"], inc={"axis.inc": cut("remote/remoteinputs.c", "float convert_adc_to_axis(")})


def detectors():
    run("detectors", [HERE / "detectors.c", SRC / "imu/movement_detector.c", SRC / "imu/raise_detector.c"])


def sensors():
    lib = Path(os.environ["SENSORLIB"])
    warn = "static uint32_t last_warn_time = 0;"
    qmi = (SRC / "imu/qmi8658/imu_driver_qmi8658.cpp").read_text(encoding="utf-8")
    assert warn in qmi
    run("sensors", [HERE / "sensors.cpp", HERE / "sensors_drv.cpp", HERE / "sensors_qmi.cpp", HERE / "stubs/stubs.c",
                    lib / "haptic/HapticDriver_DRV2605.cpp", lib / "sensor/imu/qmi8658/SensorQMI8658.cpp",
                    lib / "platform/SensorCommStatic.cpp"],
        include=[HERE / "stubs", lib, SRC / "imu/qmi8658"],
        defines=["IMU_QMI8658=1", "QMI8658_ADDR=0x6B", "HAPTIC_EN=45"],
        inc={"qmi.inc": warn + "\n" + qmi.replace(warn, "")}, extra=["-include", str(HERE / "sensors_log.h")])


def led():
    run("led", [HERE / "led.c"], include=[ROOT / "firmware/modules/config/include"], inc={"led.inc": body("src/remote/led.c")})


def buzzer():
    for level in (1, 0): # the pin's active level
        run(f"buzzer_{level}", [HERE / "buzzer.c"], defines=[f"BUZZER_LEVEL={level}"], inc={"buzzer.inc": body("src/remote/buzzer.c")})


def inputs():
    """The stick task, the button and the input router together."""
    button = ROOT / "firmware/components/button"
    run("inputs", [HERE / "inputs.c", HERE / "stubs/stubs.c"],
        include=[HERE / "stubs", ROOT / "firmware/modules/config/include", button / "include", button / "interface"],
        defines=["INPUT_RATE_MS=10", "JOYSTICK_BUTTON_LEVEL=0", "I2C_SDA=1", "I2C_SCL=1"],
        inc={"remoteinputs.inc": body("src/remote/remoteinputs.c"),
             "input_router.inc": body("src/remote/input_router.c"),
             "iot_button.inc": body("components/button/iot_button.c"),
             "button_gpio.inc": body("components/button/button_gpio.c")})


def pins():
    """Checks and texts for the input pins, for each board."""
    text = (SRC / "remote/remoteinputs.c").read_text(encoding="utf-8")
    code = text[text.index("uint64_t input_pins_adc_capable_mask()"):text.index("static void release_unused_pin(")]
    for board in ("avaspark_esp32s3_touch_128", "leafblaster_esp32s3_touch_amoled_143_co5300",
                  "leafblaster_esp32s3_touch_amoled_143_sh8601", "pingumote_esp32s3_touch_amoled_132",
                  "waveshare_esp32s3_touch_amoled_206"):
        defines = board_defines(board)
        if "CONFIG_ESP_CONSOLE_USB_SERIAL_JTAG=y" in (ROOT / f"sdkconfig.{board}").read_text().splitlines():
            defines.append("CONFIG_ESP_CONSOLE_USB_SERIAL_JTAG=1")
        run("pins_" + board, [HERE / "pins.c"], defines=defines, inc={"pins.inc": code})


def arithmetic():
    """Only checks the arithmetic of the emulator."""
    run("arithmetic", [HERE / "arithmetic.c"])
    (GOLDEN / "arithmetic.txt").unlink()


ALL = {f.__name__: f for f in (arithmetic, axis, detectors, sensors, led, buzzer, inputs, pins)}
for name in sys.argv[1:] or ALL:
    ALL[name]()
