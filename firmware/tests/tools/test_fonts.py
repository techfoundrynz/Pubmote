"""The font plan of the Rust build against scripts/slint_fonts.py. Old test: tests/test_slint_fonts.py."""
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "scripts"))
from slint_fonts import font_settings

PANELS = [(240, 240), (466, 466), (410, 502)]


class FontPlanTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        """Run the font part of crates/ui/build.rs on its own; the whole build script takes minutes."""
        source = (ROOT / "firmware/crates/ui/build.rs").read_text(encoding="utf-8")
        part = re.search(r"\n    let scale = .*?(?=\n    let slint = )", source, re.S)
        assert part, "crates/ui/build.rs changed: adapt this test"
        cls.plans = {}
        with tempfile.TemporaryDirectory() as directory:
            for width, height in PANELS:
                program = Path(directory) / f"plan{width}.rs"
                program.write_text(
                    f"mod pm_board {{ pub const HOR_RES: i32 = {width}; pub const VER_RES: i32 = {height}; }}\n"
                    "fn main() {" + part[0] + '\n    for k in ["SLINT_FONT_SIZES", "SLINT_FONT_PLAN"] '
                    '{ println!("{k}={}", std::env::var(k).unwrap()); }\n}\n', encoding="utf-8")
                binary = program.with_suffix(".exe")
                subprocess.run([os.environ.get("RUSTC", "rustc"), "--edition=2024", str(program), "-o", str(binary)], check=True)
                output = subprocess.run([str(binary)], check=True, capture_output=True, text=True).stdout
                cls.plans[width, height] = dict(line.split("=", 1) for line in output.splitlines())

    def test_plan_equals_the_cpp_build_on_every_panel(self):
        for (width, height), plan in self.plans.items():
            with self.subTest(panel=(width, height)):
                self.assertEqual(plan, font_settings(min(width, height) / 240))

    def test_wordmark_has_its_exact_size_and_letters_on_every_panel(self):
        for (width, _), plan in self.plans.items():
            size = int(54 * width / 240 + .5)
            self.assertIn(str(size), plan["SLINT_FONT_SIZES"].split(","))
            saira = plan["SLINT_FONT_PLAN"].split(";")[0].split("=", 1)[1]
            self.assertIn(f"{size}:pubmote ", saira.split("/"))


if __name__ == "__main__":
    unittest.main()
