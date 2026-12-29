"""The package tools against what ESP-IDF writes."""
import hashlib
from pathlib import Path
import re
import struct
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "firmware/tools"))
import build  # noqa: E402
import boards  # noqa: E402

GOLDEN = ROOT / "firmware/tests/golden/base"


def segments(image):
    at = 24
    for _ in range(image[1]):
        address, length = struct.unpack_from("<II", image, at)
        yield address, image[at + 8:at + 8 + length]
        at += 8 + length


class BuildTest(unittest.TestCase):
    def test_partition_table(self):
        rows = build.partitions(build.PARTITIONS.read_text(encoding="utf-8"))
        # Written by gen_esp32part.py of ESP-IDF 6.1.1.
        self.assertEqual(build.partition_table(rows), (GOLDEN / "partitions.bin").read_bytes())

    def test_boards(self):
        self.assertRegex(boards.VERSION, r"^\d+\.\d+\.\d+$")
        self.assertTrue(boards.RELEASE)
        # The web tool and the API find a file by the start of its name.
        for one in boards.BOARDS:
            self.assertFalse([other for other in boards.BOARDS if other.startswith(one + "-")])

    def test_extends(self):
        with tempfile.TemporaryDirectory() as folder:
            base = Path(folder) / "base"
            base.mkdir()
            (base / "one.toml").write_text("[display]\nwidth = 1\nheight = 2\n[leds]\npin = 3\n[acc1]\npin = 4\n")
            board = Path(folder) / "board.toml"
            board.write_text('extends = "one"\nrelease = false\nleds = false\n[display]\nwidth = 5\n[power]\nusb = false\n')
            self.assertEqual(boards.load(board), {"display": {"width": 5, "height": 2}, "acc1": {"pin": 4},
                                                  "release": False, "power": {"usb": False}})

    def test_bootloaders(self):
        self.assertEqual({path.name for path in (ROOT / "firmware/bootloader").glob("*.bin")},
                         {f"{flash}-{console}.bin" for flash in ("dio", "qio") for console in ("uart", "usb")})
        for path in [boards.bootloader(board) for board in boards.BOARDS] + [ROOT / "firmware/bootloader/qio-uart.bin"]:
            with self.subTest(path.name):
                image = path.read_bytes()
                # Chip ESP32-S3; started from flash in DIO mode with 80 MHz and 16 MB.
                self.assertEqual((image[0], image[2], image[3], image[12]), (0xE9, 2, 0x4F, 9))
                self.assertLessEqual(len(image), build.PARTITION_TABLE_AT)
                self.assertEqual(hashlib.sha256(image[:-32]).digest(), image[-32:])
                checksum = 0xEF
                for _, data in segments(image):
                    for byte in data:
                        checksum ^= byte
                self.assertEqual(image[-33], checksum)
                description = next(data for _, data in segments(image))[:80]
                self.assertEqual(description[8:14], b"v6.1.1")

    def test_every_program_uses_the_same_slint(self):
        pins = {}
        for path in (ROOT / "firmware").rglob("Cargo.toml"):
            for pin in re.findall(r'git = "([^"]*/slint)", tag = "([^"]+)"', path.read_text(encoding="utf-8")):
                pins.setdefault(pin, []).append(path)
        self.assertEqual(len(pins), 1, pins)

    def test_merged(self):
        image = build.merged([(0x10, b"cd"), (0, b"ab")])
        self.assertEqual(len(image), 16 << 20)
        self.assertEqual(image[:20], b"ab" + b"\xff" * 14 + b"cd" + b"\xff" * 2)
        with self.assertRaises(ValueError):
            build.merged([(0, b"abc"), (2, b"d")])


if __name__ == "__main__":
    unittest.main()
