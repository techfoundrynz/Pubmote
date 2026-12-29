"""The sizes and characters of the bitmap fonts, for every panel size."""
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[3]
DIGITS = "0123456789.,- "
# Text size in the pages -> pixels. A missing size is drawn with the next one, so a letter looks too small or large.
PANELS = {
    (240, 240): {10: 10, 11: 11, 12: 12, 14: 14, 28: 28, 48: 48, 54: 54, 64: 64},
    (466, 466): {10: 19, 11: 21, 12: 23, 14: 27, 28: 54, 48: 93, 54: 105, 64: 124},
    (410, 502): {10: 17, 11: 19, 12: 21, 14: 24, 28: 48, 48: 82, 54: 92, 64: 109},
}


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

    def test_every_size_has_its_characters(self):
        for panel, plan in self.plans.items():
            with self.subTest(panel=panel):
                px = PANELS[panel]
                small = "/".join(str(px[size]) for size in (10, 11, 12, 14, 28))
                self.assertEqual(plan["SLINT_FONT_SIZES"], ",".join(map(str, px.values())))
                self.assertEqual(plan["SLINT_FONT_PLAN"], ";".join([
                    f"Saira Thin SemiBold={small}/{px[48]}:{DIGITS}/{px[54]}:pubmote /{px[64]}:{DIGITS}",
                    f"JetBrains Mono Medium={small}",
                    f"lucide=@own/{px[14]}",
                ]))


if __name__ == "__main__":
    unittest.main()
