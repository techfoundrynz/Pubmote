"""The package tools against what ESP-IDF and the C++ firmware write."""
import hashlib
from pathlib import Path
import struct
import sys
import unittest

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "firmware/tools"))
import build  # noqa: E402
import build_bootloader  # noqa: E402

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
        # Written by gen_esp32part.py of ESP-IDF 6.1.1 in a build of the C++ firmware.
        self.assertEqual(build.partition_table(rows), (GOLDEN / "partitions.bin").read_bytes())

    def test_boards(self):
        envs = [path.name.removeprefix("sdkconfig.") for path in ROOT.glob("sdkconfig.*_*")]
        self.assertEqual(sorted(envs), sorted(build.BOARDS))
        version, default = build.platformio()
        self.assertRegex(version, r"^\d+\.\d+\.\d+$")
        self.assertLessEqual(set(default), set(build.BOARDS))

    def test_bootloaders(self):
        for board in build.BOARDS:
            with self.subTest(board):
                image = build_bootloader.bootloader_for(board).read_bytes()  # Also checks the settings.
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

    def test_merged(self):
        image = build.merged([(0x10, b"cd"), (0, b"ab")])
        self.assertEqual(len(image), 16 << 20)
        self.assertEqual(image[:20], b"ab" + b"\xff" * 14 + b"cd" + b"\xff" * 2)
        with self.assertRaises(ValueError):
            build.merged([(0, b"abc"), (2, b"d")])


if __name__ == "__main__":
    unittest.main()
