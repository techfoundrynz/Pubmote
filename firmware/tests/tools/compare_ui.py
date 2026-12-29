#!/usr/bin/env python3
"""Draw every screen with the C++ project's simulator and with the Rust UI, and compare them.

    python firmware/tests/tools/compare_ui.py --output <directory>

Both draw the same 36 scenarios with the same data at 240x240, 466x466 and 410x502. The old simulator
interprets the .slint files and draws letters from the font files. The Rust UI is the compiled one of the
firmware, here with font files too, so that the pictures must be equal but for a few pixels.

With --device-fonts the Rust UI has the bitmap fonts of the firmware. Then letters differ, and with their
widths also positions, by a pixel or two. The C++ firmware has the same bitmaps (test_fonts.py), so this is
what the device shows, but the old simulator is no exact reference for it. The numbers:

- changed: pixels that differ by more than 2 of 255 in any colour.
- moved: pixels of the Rust picture whose colour, give or take --tolerance, does not occur in the 3x3
  pixels around the same place in the old picture, or the other way round.
"""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

from PIL import Image, ImageChops, ImageFilter

RUST = Path(__file__).resolve().parents[2]
ROOT = RUST.parent
sys.path.insert(0, str(ROOT / "scripts"))
# Width, height, square, and a board with that panel: the Rust UI is compiled for one board.
PANELS = {"240x240": (240, 240, False, "avaspark_esp32s3_touch_128"),
          "466x466": (466, 466, False, "pingumote_esp32s3_touch_amoled_132"),
          "410x502": (410, 502, True, "waveshare_esp32s3_touch_amoled_206")}


def outside(reference, image, tolerance):
    """Mask of the pixels of `image` whose colour is not between the darkest and the brightest around it."""
    low = ImageChops.subtract(reference.filter(ImageFilter.MinFilter(3)), image)
    high = ImageChops.subtract(image, reference.filter(ImageFilter.MaxFilter(3)))
    channels = ImageChops.lighter(low, high).split()
    worst = ImageChops.lighter(ImageChops.lighter(channels[0], channels[1]), channels[2])
    return worst.point(lambda value: 255 if value > tolerance else 0)


def compare(old, new, tolerance):
    """(changed, moved, box of the moved pixels)"""
    with Image.open(old) as a, Image.open(new) as b:
        a, b = a.convert("RGB"), b.convert("RGB")
    if a.size != b.size:
        raise ValueError(f"{old.name}: {a.size} and {b.size}")
    channels = ImageChops.difference(a, b).split()
    worst = ImageChops.lighter(ImageChops.lighter(channels[0], channels[1]), channels[2])
    changed = sum(worst.histogram()[3:])
    moved = ImageChops.lighter(outside(a, b, tolerance), outside(b, a, tolerance))
    return changed, moved.histogram()[255], moved.getbbox()


def draw_old(panel, output):
    width, height, square, _ = PANELS[panel]
    command = [sys.executable, str(ROOT / "scripts/simulator.py"), "capture", "--width", str(width),
               "--height", str(height), "--snapshot-dir", str(output)]
    subprocess.run(command + (["--square"] if square else []), cwd=ROOT, check=True)


def draw_new(panel, output, cargo, device_fonts):
    environ = os.environ | {"PUBMOTE_BOARD": PANELS[panel][3]}
    command = [*cargo, "run", "--locked"]
    if not device_fonts:
        environ["PUBMOTE_FONT_FILES"] = "1"
        command += ["--features", "font-files"]
    command += ["--bin", "ui-capture", str(output)]
    subprocess.run(command, cwd=RUST / "simulator", env=environ, check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--panel", choices=PANELS, action="append", help="default: all three")
    parser.add_argument("--old", type=Path, help="Directory with <panel>/*.png of an earlier run, instead of drawing them")
    parser.add_argument("--new", type=Path, help="The same for the Rust UI")
    parser.add_argument("--cargo", nargs="+", default=["cargo"], help="Command to use for Cargo")
    parser.add_argument("--tolerance", type=int, default=24)
    parser.add_argument("--device-fonts", action="store_true", help="Draw with the bitmap fonts of the firmware")
    parser.add_argument("--max-changed", type=float, help="Fail if a picture has more changed pixels than this, in percent. "
                        "Default: 0.01, and no limit with --device-fonts")
    args = parser.parse_args()
    from simulator_visuals import build_report
    limit = args.max_changed if args.max_changed is not None else 100 if args.device_fonts else 0.01

    panels = args.panel or list(PANELS)
    pictures = {}
    for kind, given in (("old", args.old), ("new", args.new)):
        pictures[kind] = given.resolve() if given else args.output.resolve() / "pictures" / kind
        for panel in panels if not given else []:
            directory = pictures[kind] / panel
            if directory.exists():
                shutil.rmtree(directory)
            if kind == "old":
                draw_old(panel, directory)
            else:
                draw_new(panel, directory, args.cargo, args.device_fonts)
    rows, failed = [], False
    for panel in panels:
        names = {kind: {p.name for p in (pictures[kind] / panel).glob("*.png")} for kind in pictures}
        for name in sorted(names["old"] ^ names["new"]):
            print(f"{panel}/{name}: only in {'old' if name in names['old'] else 'new'}")
            failed = True
        size = PANELS[panel][0] * PANELS[panel][1]
        for name in sorted(names["old"] & names["new"]):
            changed, moved, box = compare(pictures["old"] / panel / name, pictures["new"] / panel / name, args.tolerance)
            rows.append({"panel": panel, "name": name[:-4], "changed": changed / size * 100, "moved": moved / size * 100, "box": box})
            failed |= changed / size * 100 > limit
    failed |= not rows
    print("| Panel | Screen | Changed % | Moved % | Box of the moved pixels |\n| --- | --- | --- | --- | --- |")
    for row in sorted(rows, key=lambda r: -r["moved"]):
        print(f"| {row['panel']} | {row['name']} | {row['changed']:.3f} | {row['moved']:.3f} | {row['box'] or ''} |")
    for panel in panels:
        build_report(pictures["old"] / panel, pictures["new"] / panel, args.output.resolve() / "report" / panel,
                     f"C++ project's simulator and Rust UI, {panel}")
    (args.output / "compare.json").write_text(json.dumps(rows, indent=1), encoding="utf-8")
    return failed


if __name__ == "__main__":
    sys.exit(main())
