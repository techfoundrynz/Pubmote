"""The UI in a browser, and pictures of every page. See docs/simulator.md.

    python firmware/simulator/browser/browser.py serve      # build it and open it at http://127.0.0.1:8080
    python firmware/simulator/browser/browser.py build      # the static page in build/simulator/web-dist
    python firmware/simulator/browser/browser.py run        # the same UI in a window, without a browser
    python firmware/simulator/browser/browser.py capture --snapshot-dir <folder>
    python firmware/simulator/browser/browser.py test

It reads the .slint files when it starts and shows made-up data: no code of the firmware runs here. So it can
also draw the pages of another checkout (--ui-root), which the visual comparison of a pull request does.
`firmware/simulator/simulator.py` runs the firmware itself.
"""
import argparse
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
BUILD = ROOT / "build"


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("command", choices=("build", "serve", "run", "test", "capture"), nargs="?", default="serve")
    parser.add_argument("--width", type=int, default=466)
    parser.add_argument("--height", type=int, default=466)
    parser.add_argument("--square", action="store_true")
    parser.add_argument("--ui-root", type=Path, help="Checkout with the pages to draw. Default: this one")
    parser.add_argument("--snapshot-dir", type=Path, default=BUILD / "simulator/snapshots", help="Folder for the pictures")
    parser.add_argument("--port", type=int, default=8080, help="Local web server port")
    parser.add_argument("--baseline", action="store_true", help="capture: accept older pages that lack properties or screens")
    args = parser.parse_args()
    if args.baseline and args.command != "capture":
        parser.error("--baseline is only available for capture")
    if not 120 <= args.width <= 1200 or not 120 <= args.height <= 1200:
        parser.error("panel dimensions must be between 120 and 1200")
    if not shutil.which("cargo"):
        parser.error("Install Rust (rustup) and restart your terminal so cargo is on PATH.")
    # The default toolchain of the computer may be the one for the remote.
    environ = {"RUSTUP_TOOLCHAIN": "stable", "SLINT_BACKEND": "winit-software", **os.environ}
    environ.setdefault("CARGO_TARGET_DIR", str(HERE / "target"))
    if args.command in ("build", "serve"):
        return build_web(environ, args)
    command = ["cargo", "run", "--locked", "--bin", "pubremote-simulator", "--", "--root", str(ROOT),
               "--ui-root", str((args.ui_root or ROOT).resolve()), "--snapshot-dir", str(args.snapshot_dir.resolve()),
               "--width", str(args.width), "--height", str(args.height)]
    command += [flag for flag, on in (("--square", args.square), ("--smoke-test", args.command == "test"),
                                      ("--capture", args.command == "capture"), ("--baseline", args.baseline)) if on]
    return subprocess.call(command, cwd=HERE, env=environ)


def build_web(environ, args):
    subprocess.check_call(["cargo", "build", "--locked", "--lib", "--release", "--target", "wasm32-unknown-unknown"],
                          cwd=HERE, env=environ)
    lock = (HERE / "Cargo.lock").read_text(encoding="utf-8")
    version = re.search(r'name = "wasm-bindgen"\nversion = "([^"]+)"', lock).group(1)
    tools = BUILD / "wasm-tools"
    bindgen = tools / "bin" / ("wasm-bindgen.exe" if os.name == "nt" else "wasm-bindgen")
    if not bindgen.exists() or subprocess.check_output([str(bindgen), "--version"], text=True).strip() != f"wasm-bindgen {version}":
        subprocess.check_call(["cargo", "install", "wasm-bindgen-cli", "--version", version, "--locked", "--root", str(tools)],
                              env={**environ, "CARGO_TARGET_DIR": str(tools / "target")})
    dist = BUILD / "simulator/web-dist"
    if dist.exists():
        shutil.rmtree(dist)
    dist.mkdir(parents=True)
    target = Path(environ["CARGO_TARGET_DIR"])
    subprocess.check_call([str(bindgen), "--target", "web", "--out-dir", str(dist / "pkg"),
                           str(target / "wasm32-unknown-unknown/release/pubremote_web.wasm")])
    shutil.copytree(HERE / "web", dist, dirs_exist_ok=True)
    shutil.copy2(HERE.parent / "controls.slint", dist)
    shutil.copytree(ROOT / "firmware/slint", dist / "firmware/slint", ignore=shutil.ignore_patterns("*.py"))
    report = BUILD / "visual-report/report"
    if report.exists():
        shutil.copytree(report, dist / "report")
    print(f"Browser simulator built: {dist}")
    if args.command == "serve":
        print(f"Open http://127.0.0.1:{args.port}")
        return subprocess.call([sys.executable, "-m", "http.server", str(args.port),
                                "--bind", "127.0.0.1", "--directory", str(dist)])
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
