"""Board constants of the Rust firmware against platformio.ini and the C++ headers, for every board.

`crates/board/build.rs` turns platformio.ini into constants and repeats the defaults of config.h. The
C preprocessor is the judge here: the same flags and the real headers go through it, and each value
must be equal. So a wrong default, a lost flag or a wrong meaning of "pin not set" fails.
"""
import configparser
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[3]
BOARD = ROOT / "firmware/crates/board"
CC = next((c for c in (os.environ.get("CC"), "cc", "gcc", "clang") if c and shutil.which(c)), None)
BOARDS = [
    "avaspark_esp32s3_touch_128",
    "leafblaster_esp32s3_touch_amoled_143_co5300",
    "leafblaster_esp32s3_touch_amoled_143_sh8601",
    "pingumote_esp32s3_touch_amoled_132",
    "waveshare_esp32s3_touch_amoled_206",
]
# A default that C++ only defines together with a feature: no feature, nothing to compare.
ONLY_WITH = {
    "ACC1_POWER_ON_LEVEL": "ACC1_POWER", "ACC2_POWER_ON_LEVEL": "ACC2_POWER", "ACC2_POWER_DEFAULT_LEVEL": "ACC2_POWER",
    "LED_COUNT": "LED_DATA", "QMI8658_ADDR": "IMU_QMI8658",
}
# C++ tests these with #ifdef and has no value for "not set": 0 gap, backlight active high.
NO_DEFAULT = {"PANEL_X_GAP": 0, "PANEL_Y_GAP": 0, "DISP_BL_HIGH_LEVEL": 1}


def exe(path):
    return path.with_suffix(".exe") if os.name == "nt" else path


def build_flags(ini, section):
    """PlatformIO's own rules, read with configparser: extends, ${a.b}, `;` comments."""
    def get(name, key):
        value = ini[name].get(key)
        if value is None:
            return get(ini[name]["extends"], key) if "extends" in ini[name] else ""
        value = "\n".join(re.split(r"(?:^|\s);", line)[0] for line in value.splitlines())
        return re.sub(r"\$\{([^}]+)\.([^.}]+)\}", lambda m: get(m[1], m[2]), value)
    return get(section, "build_flags"), get(section, "custom_firmware_version")


# Options of ESP-IDF, which the C++ code does not name.
SDKCONFIG = {
    "FLASH_QIO": "CONFIG_ESPTOOLPY_FLASHMODE_QIO", "PSRAM_OCTAL": "CONFIG_SPIRAM_MODE_OCT",
    "CODE_IN_PSRAM": "CONFIG_SPIRAM_FETCH_INSTRUCTIONS", "CONSOLE_UART": "CONFIG_ESP_CONSOLE_UART_DEFAULT",
}


class BoardTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.directory = tempfile.TemporaryDirectory(prefix="pubmote-board-")
        cls.addClassCleanup(cls.directory.cleanup)
        cls.temp = Path(cls.directory.name)
        cls.rustc = os.environ.get("RUSTC", "rustc")
        cls.generator = exe(cls.temp / "generator")
        subprocess.run([cls.rustc, "--edition=2024", str(BOARD / "build.rs"), "-o", str(cls.generator)], check=True)
        cls.ini = configparser.ConfigParser(interpolation=None)
        cls.ini.read(ROOT / "platformio.ini", encoding="utf-8")
        cls.boards = {board: cls.constants(board) for board in BOARDS}

    @classmethod
    def constants(cls, board, **extra):
        """Every `pub const` of pm-board, as the compiler sees it: name -> text of {:?}."""
        out = cls.temp / board
        out.mkdir(exist_ok=True)
        env = {k: v for k, v in os.environ.items() if k not in ("RELEASE_VARIANT", "API_BASE_URL", "BUILD_ID")}
        env |= {"CARGO_MANIFEST_DIR": str(BOARD), "OUT_DIR": str(out), "PUBMOTE_BOARD": board, **extra}
        subprocess.run([str(cls.generator)], env=env, check=True, stdout=subprocess.DEVNULL)
        text = (out / "board.rs").read_text(encoding="utf-8") + (BOARD / "src/lib.rs").read_text(encoding="utf-8")
        names = re.findall(r"^pub const (\w+):", text, re.M)
        subprocess.run([cls.rustc, "--edition=2024", "--crate-type=lib", "--crate-name=pm_board", str(BOARD / "src/lib.rs"),
                        "-o", str(out / "libpm_board.rlib")], env=env, check=True)
        main = out / "main.rs"
        main.write_text("fn main() {" + "".join(f'println!("{n}={{:?}}", pm_board::{n});' for n in names) + "}")
        subprocess.run([cls.rustc, "--edition=2024", str(main), "--extern", f"pm_board={out / 'libpm_board.rlib'}",
                        "-o", str(exe(out / "main"))], env=env, check=True)
        output = subprocess.run([str(exe(out / "main"))], check=True, capture_output=True, text=True).stdout
        return dict(line.split("=", 1) for line in output.splitlines())

    def test_all_esp32s3_boards_are_covered(self):
        found = sorted(s[4:] for s in self.ini.sections() if s.startswith("env:") and "esp32s3" in s)
        self.assertEqual(found, sorted(BOARDS))

    def test_every_flag_reaches_the_rust_constants(self):
        for board, constants in self.boards.items():
            flags, version = build_flags(self.ini, f"env:{board}")
            pairs = re.findall(r"-D\s*(\w+)(?:=(\S+))?", flags)
            self.assertGreater(len(pairs), 20, board)
            for name, text in pairs:
                with self.subTest(board=board, flag=name):
                    value = int(text or "1", 0)
                    self.assertIn(constants[name], {str(value), f"Some({value})", str(bool(value)).lower()})
            self.assertEqual(constants["VERSION"], f'"{version}"')
            self.assertEqual(".".join(constants[f"VERSION_{p}"] for p in ("MAJOR", "MINOR", "PATCH")), version)
            self.assertEqual(constants["BOARD"], f'"{board}"')

    @unittest.skipUnless(CC, "needs a C preprocessor (CC, cc, gcc or clang)")
    def test_values_and_defaults_equal_the_cpp_headers(self):
        sy6970 = (ROOT / "firmware/src/charge/sy6970/charge_driver_sy6970.cpp").read_text(encoding="utf-8")
        adc = (ROOT / "firmware/src/charge/adc/charge_driver_adc.h").read_text(encoding="utf-8")
        defaults = "\n".join(re.findall(r"#ifndef SY6970_\w+\n\s*#define[^\n]*\n#endif", sy6970)
                             + re.findall(r"#ifndef BAT_ADC\w*[^\n]*\n\s*#define[^\n]*\n#endif", adc))
        self.assertEqual(defaults.count("#ifndef"), 5)
        for board, constants in self.boards.items():
            flags, _ = build_flags(self.ini, f"env:{board}")
            probe = '#include "config.h"\n' + defaults + "\n"
            options = (ROOT / f"sdkconfig.{board}").read_text(encoding="utf-8").splitlines()
            for name, option in SDKCONFIG.items():
                self.assertEqual(constants[name], "true" if f"{option}=y" in options else "false", (board, name))
            for name, value in constants.items():
                if name in SDKCONFIG:
                    continue
                if value.startswith('"'):
                    probe += f"pm_text_{name} {name}\n" if name in ("RELEASE_VARIANT", "API_BASE_URL") else ""
                elif name.startswith("VERSION_"):
                    pass  # C++ gets these from prebuild_hook.py. The flag test above compares them.
                elif value == "None":
                    probe += f"#if defined({name}) && ({name}) >= 0\n#error {name} is set in C++ and None in Rust\n#endif\n"
                else:
                    number = re.sub(r"Some\((.*)\)", r"\1", value).replace("true", "1").replace("false", "0")
                    self.assertRegex(number, r"^-?\d+$", name)
                    probe += (f"#ifdef {name}\n#if ({name}) != ({number})\n#error {name} differs, Rust has {number}\n#endif\n"
                              f"#else\npm_undefined {name} {number}\n#endif\n")
            source = self.temp / f"{board}.c"
            source.write_text(probe, encoding="utf-8")
            defines = [f"-D{n}={v or '1'}" for n, v in re.findall(r"-D\s*(\w+)(?:=(\S+))?", flags)]
            run = subprocess.run([CC, "-E", "-P", f"-I{ROOT / 'firmware/modules/config/include'}", *defines, str(source)],
                                 capture_output=True, text=True)
            self.assertEqual(run.returncode, 0, f"{board}:\n{run.stderr}")
            for name, number in re.findall(r"^pm_undefined (\w+) (-?\d+)$", run.stdout, re.M):
                with self.subTest(board=board, undefined=name):
                    if name in ONLY_WITH:
                        self.assertEqual(constants[ONLY_WITH[name]] in ("None", "false"), True)
                    elif name in NO_DEFAULT:
                        self.assertEqual(int(number), NO_DEFAULT[name])
                    else:
                        # A feature switch that C++ tests with #ifdef: it must be off in Rust.
                        self.assertEqual((constants[name], number), ("false", "0"))
            texts = dict(re.findall(r'^pm_text_(\w+) (".*")$', run.stdout, re.M))
            self.assertEqual(texts, {k: constants[k] for k in ("RELEASE_VARIANT", "API_BASE_URL")})

    def test_release_values_come_from_the_environment(self):
        constants = self.constants(BOARDS[3], RELEASE_VARIANT="release", BUILD_ID="12ab34cd", API_BASE_URL="http://x")
        self.assertEqual([constants[k] for k in ("RELEASE_VARIANT", "BUILD_ID", "API_BASE_URL")],
                         ['"release"', '"12ab34cd"', '"http://x"'])

    def test_unknown_flag_fails_the_build(self):
        # Counterpart of the CMake cache tests: an input that changed must not be ignored silently.
        project = self.temp / "project"
        (project / "firmware/crates/board").mkdir(parents=True)
        text = (ROOT / "platformio.ini").read_text(encoding="utf-8")
        (project / "platformio.ini").write_text(text.replace("-D TX_RATE_MS=20", "-D TX_RATE_MS=20\n  -D BRAND_NEW=1"), encoding="utf-8")
        run = subprocess.run([str(self.generator)], capture_output=True, text=True, env={
            **os.environ, "CARGO_MANIFEST_DIR": str(project / "firmware/crates/board"), "OUT_DIR": str(project)})
        self.assertNotEqual(run.returncode, 0)
        self.assertIn("BRAND_NEW", run.stderr)

    def test_cargo_rebuilds_when_platformio_ini_changes(self):
        run = subprocess.run([str(self.generator)], capture_output=True, text=True, check=True, env={
            **os.environ, "CARGO_MANIFEST_DIR": str(BOARD), "OUT_DIR": str(self.temp)})
        watched = [Path(p).resolve() for p in re.findall(r"^cargo:rerun-if-changed=(.*)$", run.stdout, re.M)]
        self.assertIn(ROOT / "platformio.ini", watched)
        for name in ("PUBMOTE_BOARD", "RELEASE_VARIANT", "API_BASE_URL", "BUILD_ID"):
            self.assertIn(f"cargo:rerun-if-env-changed={name}", run.stdout)


if __name__ == "__main__":
    unittest.main()
