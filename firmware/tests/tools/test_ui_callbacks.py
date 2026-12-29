"""Every callback of the page global `UiState` has a handler in the firmware. Slint ignores one without a handler."""
from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parents[3]


def callbacks():
    source = (ROOT / "firmware/src/slint/app-window.slint").read_text(encoding="utf-8")
    state = re.search(r"export global UiState \{.*?^\}", source, re.S | re.M)[0]
    return {name.replace("-", "_") for name in re.findall(r"^\s*callback ([\w-]+)", state, re.M)}


class CallbackTest(unittest.TestCase):
    def test_every_callback_has_one_handler(self):
        names = callbacks()
        self.assertGreater(len(names), 60)
        code = "".join(p.read_text(encoding="utf-8") for p in (ROOT / "firmware/crates/screens/src").rglob("*.rs"))
        for name in sorted(names):
            with self.subTest(name):
                self.assertRegex(code, rf"\bon_{name}\s*\(")


if __name__ == "__main__":
    unittest.main()
