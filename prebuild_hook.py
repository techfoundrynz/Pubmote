Import("env")

from datetime import datetime
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def write_if_changed(path, content):
    """Keep timestamps stable when generation produces identical bytes."""
    path = Path(path)
    if path.exists() and path.read_bytes() == content:
        return
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as output:
        output.write(content)
        temporary = output.name
    os.replace(temporary, path)


project_dir = Path(env.subst("$PROJECT_DIR"))
sys.path.insert(0, str(project_dir / "scripts"))
from slint_codegen import split_resource_declarations, prepare_font_sources
from slint_fonts import font_settings as make_font_settings
from cmake_inputs import CACHE_VARIABLE, cmake_input_fingerprint, invalidate_cmake_cache, invalidate_bootloader_cache
build_dir = Path(env.subst("$BUILD_DIR")).resolve()
generated_dir = build_dir / "slint_generated"
generated_dir.mkdir(parents=True, exist_ok=True)

# PlatformIO caches the bootloader's CMake model separately from the app. A
# changed sdkconfig can otherwise rebuild only the app and leave flash mode (or
# other boot settings) stale in bootloader.bin.
if invalidate_bootloader_cache(build_dir, project_dir / f"sdkconfig.{env['PIOENV']}"):
    print("[CMake] SDK settings changed; refreshing bootloader configuration")

# Only metadata consumers rebuild when the date or firmware version changes.
version = env.GetProjectOption("custom_firmware_version")
major, minor, patch = version.split(".")
build_id = hashlib.md5(f"{env['PIOENV']}_{version}_{datetime.now():%Y%m%d}".encode()).hexdigest()[:8]
metadata = (
    '#pragma once\n'
    f'#define HW_TYPE "{env["PIOENV"]}"\n'
    f'#define BUILD_ID "{build_id}"\n'
    f'#define VERSION_MAJOR {major}\n'
    f'#define VERSION_MINOR {minor}\n'
    f'#define VERSION_PATCH {patch}\n'
)
write_if_changed(build_dir / "build_metadata.h", metadata.encode())
env.AppendUnique(CPPPATH=[str(build_dir)])

# CMake and Slint must agree on the number and names of generated sources.
cpp_count = int(env.GetProjectOption("custom_slint_cpp_files", "8"))
if not 1 <= cpp_count <= 32:
    raise ValueError("custom_slint_cpp_files must be between 1 and 32")
cmake_args = env.BoardConfig().get("build.cmake_extra_args", "")
cmake_args = f"{cmake_args} -DSLINT_CPP_FILES={cpp_count}"
# PlatformIO checks only the root/application CMakeLists timestamps. Component
# source lists and included manifests need content-based tracking too; otherwise
# a removed source remains in its cached compilation graph.
threshold = os.environ.get("PUBREMOTE_MALLOC_THRESHOLD", "")
if threshold:
    if not threshold.isdecimal() or int(threshold) > 16384:
        raise ValueError("PUBREMOTE_MALLOC_THRESHOLD must be an integer from 0 to 16384")
    env.Append(CPPDEFINES=[("SLINT_MALLOC_THRESHOLD", int(threshold))])
cmake_fingerprint = cmake_input_fingerprint(project_dir, cmake_args + "\nmalloc-threshold=" + threshold)
if invalidate_cmake_cache(build_dir, cmake_fingerprint):
    print("[CMake] Project build definitions changed; refreshing configuration")
env.BoardConfig().update("build.cmake_extra_args", f"{cmake_args} -D{CACHE_VARIABLE}={cmake_fingerprint}")

compiler_name = "slint-compiler.exe" if os.name == "nt" else "slint-compiler"
compiler = build_dir / "slint-prebuilt" / compiler_name
output_names = ["app-window.h"] + [f"app-window-{i}.cpp" for i in range(cpp_count)]
outputs = [generated_dir / name for name in output_names] + [generated_dir / "app-window-resources.h"]
placeholder = b"// Slint placeholder; generated during the build.\n"


def is_placeholder(path):
    return (path.exists() and path.stat().st_size <= len(placeholder) + 1
            and path.read_bytes().replace(b"\r\n", b"\n") == placeholder)


needs_generation = any(
    not output.exists() or is_placeholder(output)
    for output in outputs
)
# CMake needs the .cpp paths to exist while configuring. Headers must never be
# placeholders: the persistent SCons signature database survives a clean and
# would otherwise treat recreated placeholders as up-to-date derived targets.
for output in outputs:
    if output.suffix == ".cpp" and not output.exists():
        output.write_bytes(placeholder)
    elif output.suffix == ".h" and is_placeholder(output):
        output.unlink()


def macro_value(name, default=None):
    for flag in env.get("BUILD_FLAGS", []):
        if not isinstance(flag, str):
            continue
        compact = flag.replace("-D ", "-D", 1)
        if compact.startswith(f"-D{name}="):
            return compact.split("=", 1)[1].strip()
    return default


width = int(macro_value("HOR_RES", "240"))
height = int(macro_value("VER_RES", "240"))
scale = float(macro_value("SCALE_FONT", str(min(width, height) / 240.0)))
font_settings = make_font_settings(scale)
font_settings["SLINT_FONT_PLAN"] = macro_value("FONT_PLAN", font_settings["SLINT_FONT_PLAN"]).replace('\\"', '"').replace("\\'", "'").strip("\"'")


def compile_slint_files(target, source, env):
    if not compiler.is_file():
        raise RuntimeError(f"Slint compiler was not staged by CMake: {compiler}")
    print(f"[Slint Compiler] Compiling app-window.slint into {cpp_count} C++ files")
    # Generate off to the side, then preserve unchanged outputs. Bare output
    # filenames keep generated includes independent of the build directory.
    with tempfile.TemporaryDirectory(dir=generated_dir) as temporary:
        args = [str(compiler), str(project_dir / "firmware/src/slint/app-window.slint"),
                "-I", str(project_dir / "firmware/src/slint"),
                "-I", str(project_dir / "firmware/src/slint/ui"),
                "--embed-resources", "embed-for-software-renderer", "-o", output_names[0]]
        for name in output_names[1:]:
            args.extend(["--cpp-file", name])
        result = subprocess.run(args, cwd=temporary, env={**os.environ, **font_settings},
                                capture_output=True, text=True, encoding="utf-8")
        if result.returncode:
            raise RuntimeError(f"Slint compilation failed:\n{result.stderr}")
        public, private = split_resource_declarations((Path(temporary) / output_names[0]).read_text(encoding="utf-8"))
        write_if_changed(outputs[0], public.encode())
        write_if_changed(outputs[-1], private.encode())
        contents = []
        for name in output_names[1:]:
            content = (Path(temporary) / name).read_text(encoding="utf-8")
            include = '#include "app-window.h"'
            if content.count(include) != 1:
                raise RuntimeError(f"Unexpected Slint include layout in {name}")
            contents.append(content.replace(include, include + '\n#include "app-window-resources.h"', 1))
        for content, output in zip(prepare_font_sources(contents), outputs[1:-1]):
            write_if_changed(output, content.encode())


# Track assets, compiler upgrades and font settings as well as .slint sources.
sources = sorted((project_dir / "firmware/src/slint").rglob("*.slint"))
sources += sorted(path for path in (project_dir / "firmware/assets").rglob("*") if path.is_file())
sources.append(project_dir / "scripts/slint_fonts.py")
generated_nodes = env.Command(
    [str(path) for path in outputs],
    [str(path) for path in sources] + [str(compiler), str(project_dir / "prebuild_hook.py"),
                                     str(project_dir / "scripts/slint_codegen.py"),
                                     env.Value(json.dumps(font_settings, sort_keys=True))],
    env.VerboseAction(compile_slint_files, "Generating Slint UI"),
)
if needs_generation:
    env.AlwaysBuild(generated_nodes)

slint_dir = build_dir / "slint-prebuilt" / "current"
slint_lib = (slint_dir / "lib/libslint_cpp.a").as_posix()
env.Append(LINKFLAGS=[f"${{'-Wl,--whole-archive {slint_lib} -Wl,--no-whole-archive' if 'bootloader' not in str(TARGETS[0]) else ''}}"])
# CMake's patched copy, not the download: this -I is searched before the -isystem
# path of the CMake target, so it decides which headers are compiled.
env.AppendUnique(CPPPATH=[str(build_dir / "slint-headers")])
