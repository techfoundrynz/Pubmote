#!/usr/bin/env python3
"""Build libslint_cpp.a from a local Slint checkout and stage it into a PlatformIO build.

Normally the Slint library comes from a GitHub release, so trying a renderer change means
commit -> tag -> wait for CI -> bump the tag in platformio.ini. That is about ten minutes a
turn. This builds the same library locally and drops it over the staged copy, which
firmware/components/slint/CMakeLists.txt then reuses because it only downloads when
lib/libslint_cpp.a is missing. About a minute a turn instead.

    python scripts/use_local_slint.py                 # default env
    python scripts/use_local_slint.py --env <name>    # a specific one
    python scripts/use_local_slint.py --no-build      # stage an existing build
    python scripts/use_local_slint.py --slint-dir path/to/slint  # isolated checkout
    python scripts/use_local_slint.py --package       # also the headers and slint-compiler

Caveats:
  - Without --package, the staged headers and slint-compiler still come from the release.
    That is fine for changing renderer internals, and wrong the moment the C++ API, the
    generated code or the .slint language changes, as between two Slint versions.
  - A `pio run -t clean`, or changing SLINT_PREBUILT_TAG, restages from the release and
    silently discards what this staged. Re-run it afterwards.
"""
import argparse
import os
import shutil
import subprocess
import sys
from pathlib import Path

from prepare_slint_headers import stage_headers

REPO = Path(__file__).resolve().parents[1]
SLINT = Path("C:/Repos/slint")
TARGET = "xtensa-esp32s3-none-elf"
# Must match SLINT_MCU_FEATURES in the fork's mcu_prebuilt.yaml.
FEATURES = "freestanding,renderer-software,software-renderer-path,software-renderer-caches"
COMPILER = "slint-compiler.exe" if os.name == "nt" else "slint-compiler"
DEFAULT_ENV = "pingumote_esp32s3_touch_amoled_132"


def cargo_target_dir(slint_dir: Path) -> Path:
    target_dir = Path(os.environ.get("CARGO_TARGET_DIR", "target"))
    return target_dir if target_dir.is_absolute() else slint_dir / target_dir


def library_path(slint_dir: Path) -> Path:
    return cargo_target_dir(slint_dir) / TARGET / "release" / "libslint_cpp.a"


def build(slint_dir: Path) -> Path:
    # Slint may require a newer Rust version than the one the ESP toolchain reports,
    # although it compiles with it.
    cmd = [
        "cargo", "+esp", "rustc", "--release", "--ignore-rust-version", "-p", "slint-cpp",
        "--crate-type", "staticlib",
        "--target", TARGET, "-Zbuild-std=core,alloc",
        "--no-default-features", "--features", FEATURES,
    ]
    print(f"building: {' '.join(cmd)}")
    # CMake builds only the static library. Emitting an rlib alongside it prevents
    # fat LTO, so matching just the release profile and features is not enough.
    build_env = os.environ.copy()
    build_env.update(CARGO_INCREMENTAL="false", CARGO_PROFILE_RELEASE_LTO="fat",
                     CARGO_PROFILE_RELEASE_CODEGEN_UNITS="1")
    if subprocess.run(cmd, cwd=slint_dir, env=build_env).returncode != 0:
        sys.exit("cargo build failed")
    lib = library_path(slint_dir)
    if not lib.is_file():
        sys.exit(f"expected {lib} to exist after a successful build")
    return lib


def stage_package(slint_dir: Path, staged_dir: Path, build_compiler: bool) -> None:
    """Replace the staged headers and slint-compiler with those of the checkout."""
    if build_compiler:
        cmd = ["cargo", "build", "--release", "-p", "slint-compiler"]
        print(f"building: {' '.join(cmd)}")
        if subprocess.run(cmd, cwd=slint_dir).returncode != 0:
            sys.exit("cargo build failed")
    compiler = cargo_target_dir(slint_dir) / "release" / COMPILER
    if not compiler.is_file():
        sys.exit(f"{compiler} does not exist; run without --no-build")

    # A target folder keeps the output of each build configuration. The library is from the latest.
    outputs = (cargo_target_dir(slint_dir) / TARGET / "release" / "build").glob("slint-cpp-*/out/generated_include")
    generated = max(outputs, key=lambda path: path.stat().st_mtime, default=None)
    if generated is None:
        sys.exit("the library build left no generated headers; run without --no-build")
    include = staged_dir / "include"
    shutil.rmtree(include, ignore_errors=True)
    for source in (slint_dir / "api" / "cpp" / "include", generated):
        shutil.copytree(source, include, dirs_exist_ok=True)
    # CMake prepares the headers only when it configures.
    stage_headers(include, staged_dir.parents[1] / "slint-headers")
    shutil.copyfile(compiler, staged_dir.parent / COMPILER)
    if os.name != "nt":
        (staged_dir.parent / COMPILER).chmod(0o755)
    print(f"staged the headers and {COMPILER}")


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--env", default=DEFAULT_ENV)
    ap.add_argument("--no-build", action="store_true")
    ap.add_argument("--slint-dir", type=Path, default=SLINT, help="Slint source checkout (default: %(default)s)")
    ap.add_argument("--package", action="store_true", help="Stage the headers and slint-compiler of the checkout too")
    args = ap.parse_args()

    slint_dir = args.slint_dir.resolve()
    lib = library_path(slint_dir) if args.no_build else build(slint_dir)
    if not lib.is_file():
        sys.exit(f"{lib} does not exist; run without --no-build")

    dest = REPO / ".pio" / "build" / args.env / "slint-prebuilt" / "current" / "lib" / "libslint_cpp.a"
    if not dest.parent.is_dir():
        sys.exit(f"{dest.parent} does not exist - build the env once so the release is staged first")

    shutil.copyfile(lib, dest)
    print(f"staged {lib.stat().st_size} bytes -> {dest}")
    if args.package:
        stage_package(slint_dir, dest.parents[1], not args.no_build)

    # PlatformIO does not relink when only this archive changes - it decides the firmware is
    # up to date and skips the build entirely, so the next upload silently reflashes the
    # previous binary. Touching a source does not help either. Removing the link target is
    # what actually forces it.
    build_dir = dest.parents[3]
    removed = []
    for name in ("firmware.elf", "firmware.bin"):
        target = build_dir / name
        if target.exists():
            target.unlink()
            removed.append(name)
    if removed:
        print(f"removed {', '.join(removed)} to force a relink")
    print("now run: pio run -e", args.env)


main()
