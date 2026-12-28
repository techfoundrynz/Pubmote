"""Build and run the Rust firmware on a computer. See docs/simulator.md.

    python rust/simulator/simulator.py run                             # 466 x 466, round
    python rust/simulator/simulator.py run --width 240 --height 240    # 1.28-inch layout
    python rust/simulator/simulator.py run --width 410 --height 502 --square
    python rust/simulator/simulator.py test

The options are those of scripts/simulator.py. The panel size picks the board, because the firmware is
built for one board. The browser version still shows the UI only, so web-build and web-serve call
scripts/simulator.py.
"""
import argparse
import json
import os
from pathlib import Path
import shlex
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
# One board for each panel. The others have the same sizes.
BOARDS = {
    (240, 240): "avaspark_esp32s3_touch_128",
    (466, 466): "pingumote_esp32s3_touch_amoled_132",
    (410, 502): "waveshare_esp32s3_touch_amoled_206",
}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = ("build", "run", "test", "capture", "web-build", "web-serve")
    parser.add_argument("command", choices=commands, nargs="?", default="run")
    parser.add_argument("--width", type=int, default=466)
    parser.add_argument("--height", type=int, default=466)
    parser.add_argument("--square", action="store_true", help="Ignored: the board's panel decides it")
    parser.add_argument("--board", help="PlatformIO environment, in place of the panel size")
    parser.add_argument("--snapshot-dir", type=Path, help="Capture output directory")
    parser.add_argument("--state", type=Path, help="Keep the remote's settings here. Default: until the simulator closes")
    parser.add_argument("--new", action="store_true",
                        help="Start as a remote from the factory. Default: calibrated and paired with the simulated board")
    parser.add_argument("--console", action="store_true",
                        help="Connect the remote's USB console to this terminal")
    parser.add_argument("--script", type=Path, help="run: commands for the remote (see src/commands.rs), without windows")
    parser.add_argument("--port", type=int, default=8080, help="Local web server port")
    parser.add_argument("--cargo", default="cargo", help="Cargo command")
    args = parser.parse_args()
    if args.command.startswith("web-"):
        old = [sys.executable, str(ROOT / "scripts/simulator.py"), args.command, "--port", str(args.port)]
        return subprocess.call(old, cwd=ROOT)
    board = args.board or BOARDS.get((args.width, args.height))
    if not board:
        sizes = ", ".join(f"{w}x{h}" for w, h in BOARDS)
        parser.error(f"no board has a panel of {args.width}x{args.height}. Known: {sizes}")
    # The version that the crates need, see rust/README.md. The default of the computer may be older.
    environ = {"RUSTUP_TOOLCHAIN": "1.98.1", **os.environ, "PUBMOTE_BOARD": board}
    cargo = shlex.split(args.cargo)
    if not shutil.which(cargo[0]):
        parser.error("Install Rust (rustup) and restart your terminal so cargo is on PATH.")

    def run(directory, *arguments):
        subprocess.run([*cargo, *arguments], cwd=directory, env=environ, check=True)

    def built(directory, name):
        """Builds a program and returns its path."""
        output = subprocess.run([*cargo, "build", "--locked", "--bin", name, "--message-format", "json-render-diagnostics"],
                                cwd=directory, env=environ, check=True, stdout=subprocess.PIPE, text=True).stdout
        messages = (json.loads(line) for line in output.splitlines() if line.startswith("{"))
        return next(m["executable"] for m in messages if m.get("executable") and m["target"]["name"] == name)

    if args.command == "test":
        run(HERE, "test", "--locked")
        run(HERE / "link", "test", "--locked")
        return 0
    if args.command == "capture":
        output = args.snapshot_dir or ROOT / ".pio/simulator/snapshots"
        run(HERE, "run", "--locked", "--bin", "ui-capture", str(output.resolve()))
        return 0
    remote = built(HERE, "remote")
    options = [f"--{name}" for name in ("new", "console") if getattr(args, name)]
    options += ["--state", str(args.state)] if args.state else []
    if args.script:
        return subprocess.call([remote, *options, "--script", str(args.script)]) if args.command == "run" else 0
    window = built(HERE / "window", "pm-simulator-window")
    if args.command == "build":
        return 0
    with tempfile.TemporaryDirectory() as temporary:
        state = [] if args.state else ["--state", temporary]
        return subprocess.call([window, "--size", f"{args.width}x{args.height}", remote, *options, *state])


if __name__ == "__main__":
    sys.exit(main())
