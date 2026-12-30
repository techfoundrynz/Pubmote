"""Build and run the firmware on a computer. See docs/simulator.md.

    python firmware/simulator/simulator.py run                    # Pingumote
    python firmware/simulator/simulator.py run --board avaspark_esp32s3_touch_128
    python firmware/simulator/simulator.py test

`browser/browser.py` shows only the UI, in a browser, and in every size.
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
sys.path.insert(0, str(ROOT / "firmware/tools"))
from boards import BOARDS  # noqa: E402

DEFAULT = "pingumote_esp32s3_touch_amoled_132"


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("command", choices=("build", "run", "test", "capture"), nargs="?", default="run")
    parser.add_argument("--board", choices=BOARDS, default=DEFAULT, metavar="BOARD", help="name of a file in firmware/boards")
    parser.add_argument("--snapshot-dir", type=Path, help="Capture output directory")
    parser.add_argument("--state", type=Path, help="Keep the remote's settings and high scores here. Default: until the simulator closes")
    parser.add_argument("--new", action="store_true",
                        help="Start as a remote from the factory. Default: calibrated and paired with the simulated board")
    parser.add_argument("--console", action="store_true",
                        help="Connect the remote's USB console to this terminal")
    parser.add_argument("--script", type=Path, help="run: commands for the remote (see src/commands.rs), without windows")
    parser.add_argument("--pet", type=Path, help="Install this PNG of a pet, see docs/pets.md")
    parser.add_argument("--cargo", default="cargo", help="Cargo command")
    args = parser.parse_args()
    # The version that the crates need, see docs/development.md. The default of the computer may be older.
    environ = {"RUSTUP_TOOLCHAIN": "1.98.1", **os.environ, "PUBMOTE_BOARD": args.board}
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
        run(HERE, "test", "--locked", "--workspace")
        return 0
    if args.command == "capture":
        output = args.snapshot_dir or ROOT / "build/simulator/snapshots"
        run(HERE, "run", "--locked", "--bin", "ui-capture", str(output.resolve()))
        return 0
    remote = built(HERE, "remote")
    options = [f"--{name}" for name in ("new", "console") if getattr(args, name)]
    options += ["--state", str(args.state)] if args.state else []
    options += ["--pet", str(args.pet)] if args.pet else []
    if args.script:
        return subprocess.call([remote, *options, "--script", str(args.script)]) if args.command == "run" else 0
    window = built(HERE / "window", "pm-simulator-window")
    if args.command == "build":
        return 0
    display = BOARDS[args.board]["display"]
    with tempfile.TemporaryDirectory() as temporary:
        state = [] if args.state else ["--state", temporary]
        return subprocess.call([window, "--size", f"{display['width']}x{display['height']}", remote, *options, *state])


if __name__ == "__main__":
    try:
        sys.exit(main())
    except subprocess.CalledProcessError:  # Cargo said why.
        sys.exit(1)
    except KeyboardInterrupt:
        sys.exit(130)
