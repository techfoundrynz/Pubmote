#!/usr/bin/env python3
"""Check the module boundaries of the Rust crates. Counterpart of scripts/check_firmware_boundaries.py.

Cargo already rejects dependency cycles between crates, and Rust keeps private state private. This
checks the rules that neither of them knows: which crate may use which other one, who may touch the
hardware or start tasks, and that every source file is really compiled.
"""
from functools import lru_cache
from pathlib import Path
import posixpath
import re
import sys
import tomllib

# First-party crates each crate may use, lowest first. This is the layer list of docs/ARCHITECTURE.md, cut down to
# what is needed. It replaces the REQUIRES graph of firmware/modules. Add an edge only if the layers allow it.
_BASE = {"pm-board", "pm-core", "pm-hal"}
CRATES = {
    "pm-board": set(),
    "pm-core": {"pm-board"},
    "pm-hal": {"pm-board", "pm-core"},
    "pm-drivers": _BASE,
    "pm-storage": {"pm-core", "pm-hal"},
    "pm-settings": _BASE,
    "pm-control": _BASE | {"pm-settings"},
    "pm-net": _BASE | {"pm-storage"},  # Not pm-control: updates must not touch the control path
    "pm-services": _BASE | {"pm-drivers", "pm-storage", "pm-settings", "pm-control", "pm-net"},
    "pm-lua": {"pm-core", "pm-hal"},
    "pm-ui": {"pm-board"},
    "pm-screens": _BASE | {"pm-drivers", "pm-settings", "pm-control", "pm-net", "pm-services", "pm-lua", "pm-ui"},
    "pm-app": _BASE | {"pm-storage", "pm-settings", "pm-control", "pm-net", "pm-services", "pm-screens", "pm-ui"},
}
SLINT = {"pm-ui", "pm-screens", "pm-app"}  # Only these may depend on Slint
# Only these may name the chip crates.
HARDWARE = {"pm-hal", "pubmote"}
CHIP_CRATE = re.compile(r"\b(esp_(?!err\b|now\b)[a-z_]+|xtensa_lx\w*|esp32s3)::")

# The control path. Its delays must count ticks like FreeRTOS does, so embassy's timers are not allowed.
CONTROL_CRATE = "crates/control/src/"
# The Bluetooth host manages its connection with the timers of its library, as NimBLE did.
BLE = CONTROL_CRATE + "comms_ble.rs"
EMBASSY_TIMER = re.compile(r"^embassy_time::(Timer|Ticker|\*)")
# The button is in the same file as the stick. It was sampled from an esp_timer, which is not bound to ticks.
BUTTON_FILE = CONTROL_CRATE + "remoteinputs.rs"
STICK_LOOP = re.compile(r"\basync fn sample_stick\b.*?\n\}", re.S)
# Threads are made in one place, and async tasks are started in one place.
# The host clock wakes the tasks from a thread, as the timer interrupt does on the device.
EXEC = re.compile(r"^crates/hal/src/((esp|host)/exec(\.rs|/.*)|host/time\.rs)$")
TASKS = "crates/app/src/tasks.rs"
BOOT = "crates/app/src/boot.rs"  # Its jobs are part of the start and end with it
THREAD = re.compile(r"\bthread::(?:spawn|scope|Builder)\b|\bThreadSpawner\b|\bPsramStack\b|\btask::spawn\b|\bxTaskCreate\w*")
# Files that were written before the change to async tasks. Remove a line once its file is converted.
# The update runs on a thread that pm_hal::exec makes. Its stack is a static in PSRAM.
OWN_STACK = {"crates/net/src/update.rs"}
TO_CONVERT = {
    "crates/hal/src/esp/boot.rs", "crates/hal/src/esp/task.rs", "crates/hal/src/esp/timer.rs",
    "crates/hal/src/host/task.rs", "crates/hal/src/host/timer.rs",
}

# The atomic instruction of the ESP32-S3 does not work in PSRAM, and an ordinary heap block may lie there.
SHARED_POINTER = re.compile(r"^(?:alloc|std|core)::(?:sync::(?:Arc|Weak|\*)|task::Wake)\b|^alloc::sync$")
HEAP_ATOMIC_ALLOWED = {
    # rustls takes nothing but this type. The file makes its settings once and checks where they lie.
    "crates/net/src/tls/mod.rs", "crates/net/src/tls/provider.rs",
    # Part of `exec`. Its slot is locked with a critical section and has no atomics.
    "crates/hal/src/jobs.rs",
}
# Types that contain atomics. Structs with a field of one of them are added while checking.
ATOMIC_TYPES = {
    "AtomicWaker", "Channel", "Critical", "Mutex", "OnceLock", "PubSubChannel", "RwLock", "Semaphore", "Signal",
    "StaticCell", "Watch",
}
# Code that never runs on the device.
HOST_ONLY = re.compile(r"^crates/(?:hal/src/host/|screens/src/display/ui_fake\.rs$)")

# pm-app only connects the parts, so it needs no Slint. The self test walks through the pages.
APP_WITH_SLINT = {"crates/app/src/selftest.rs"}
# The two links carry bytes. They know nothing of settings, pairing or the connection (transport in C++).
LINKS = {"crates/control/src/comms_ble.rs", "crates/control/src/espnow.rs"}
LINK_MAY_USE = re.compile(r"^(?!crate::|pm_settings::)|^crate::comms\b|^pm_settings::types\b")
# State that other files may only reach through functions of its owner.
PRIVATE_STATE = "ConnectionState|PairingState|RemoteStats|DeviceSettings|CalibrationSettings|InputPinSettings|ImuCalibrationSettings|PairingSettings"


@lru_cache(maxsize=None)  # The tests check almost the same files many times.
def strip(source):
    """Remove comments and the contents of strings, so that neither looks like a path."""
    pattern = r'//[^\n]*|/\*.*?\*/|b?c?r(#*)".*?"\1|"(?:\\.|[^"\\])*"'
    return re.sub(pattern, lambda m: '""' if m[0][-1] in '"#' and m[0][0] != "/" else " ", source, flags=re.S)


def split_top(text):
    """Split at commas that are not inside braces."""
    parts, depth, start = [], 0, 0
    for i, char in enumerate(text):
        depth += (char == "{") - (char == "}")
        if char == "," and depth == 0:
            parts.append(text[start:i])
            start = i + 1
    return [p.strip() for p in [*parts, text[start:]] if p.strip()]


def expand(tree):
    """`a::{b, c::d}` -> `a::b`, `a::c::d`."""
    tree = re.sub(r"\s+as\s+\w+", "", tree.strip())
    if "{" not in tree:
        return [tree]
    head, rest = tree.split("{", 1)
    return [re.sub(r"\s+", "", head) + path for part in split_top(rest.rsplit("}", 1)[0]) for path in expand(part)]


@lru_cache(maxsize=None)
def paths(source, module):
    """All paths a file names, written from the crate root. `module` is the file's own path."""
    code = strip(source)
    found = []
    for tree in re.findall(r"\buse\s+([^;]+);", code):
        found += expand(tree)
    rest = re.sub(r"\buse\s+[^;]+;", " ", code)
    found += re.findall(r"\b\w+(?:::\w+)+", rest)
    result = set()
    for path in found:
        parts = path.lstrip(":").split("::")
        base = list(module)
        if parts[0] in ("super", "self"):
            while parts and parts[0] in ("super", "self"):
                if parts.pop(0) == "super" and base:
                    base.pop()
            parts = ["crate", *base, *parts]
        result.add("::".join(parts))
    return result


def module_of(relative):
    parts = list(Path(relative).with_suffix("").parts)
    return parts[:-1] if parts[-1] in ("mod", "lib", "main") else parts


def load(root):
    """The manifests and sources of all crates: path from `root`, the `rust` directory, and text."""
    files = {}
    for path in sorted((root / "crates").glob("*/Cargo.toml")) + sorted((root / "crates").glob("*/src/**/*.rs")):
        files[path.relative_to(root).as_posix()] = path.read_text(encoding="utf-8")
    return files


@lru_cache(maxsize=None)
def modules(path, text):
    """For each module that a file declares, the places where its file can be. Then the files that it includes."""
    directory, name = posixpath.split(path)
    children = directory if name in ("lib.rs", "main.rs", "mod.rs") else path.removesuffix(".rs")
    found = []
    for module in re.findall(r"\bmod\s+(\w+)\s*;", strip(text)):
        custom = re.search(r'#\[(?:cfg_attr\([^"]*|)path\s*=\s*"([^"]+)"\)?\]\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+' + module + r"\s*;", text)
        found += [f"{directory}/{custom[1]}"] if custom else [f"{children}/{module}.rs", f"{children}/{module}/mod.rs"]
    # `#[cfg_attr(..., path = "...")] mod x;` can name several files.
    found += [f"{directory}/{other}" for other in re.findall(r'\bpath\s*=\s*"([^"]+\.rs)"', text)]
    included = [f"{directory}/{other}" for other in re.findall(r'\binclude!\(\s*"([^"]+\.rs)"', text)]
    return [posixpath.normpath(p) for p in found], {posixpath.normpath(p) for p in included}


def check_files_are_compiled(files, crate, errors):
    """Every source file must be reachable through `mod` lines, or Cargo ignores it silently."""
    seen = set()
    waiting = [f"{crate}/src/{name}" for name in ("lib.rs", "main.rs")]
    while waiting:
        path = waiting.pop()
        if path in files and path not in seen:
            seen.add(path)
            found, included = modules(path, files[path])
            waiting += found
            seen |= included
    for path in files:
        if path.startswith(f"{crate}/src/") and path not in seen and "bin" not in path.split("/"):
            errors.append(f"{path}: file is not part of the crate, no `mod` line leads to it")


def check_tasks(sources, errors):
    """Who may make threads and start tasks, and which timers the control path may use."""
    for label, text in sources.items():
        source, used = strip(text), paths(text, ())
        if not EXEC.match(label):
            if label not in OWN_STACK and (THREAD.search(source) or any(THREAD.search(p) for p in used)):
                errors.append(f"{label}: threads belong to pm_hal::exec")
            # On top of that, pm-hal may start its own driver tasks.
            starts = re.search(r"#\[\s*(?:embassy_executor::)?task\b", source) or re.search(r"\bexec::spawn\b", source) or any(
                p.startswith("pm_hal::exec::spawn") for p in used)
            if starts and label not in (TASKS, BOOT) and not label.startswith("crates/hal/"):
                errors.append(f"{label}: tasks are started in {TASKS} only")
        if label == BUTTON_FILE:
            stick = STICK_LOOP.search(source)
            if not stick:
                errors.append(f"{label}: cannot find sample_stick, whose delay must count ticks")
            elif re.search(r"\b(?:Timer|Ticker|with_timeout|embassy_time)\b", stick[0]):
                errors.append(f"{label}: the stick waits with pm_hal::time, not with embassy_time")
        elif label.startswith(CONTROL_CRATE) and label != BLE and any(EMBASSY_TIMER.match(p) for p in used):
            errors.append(f"{label}: the control path waits with pm_hal::time, not with embassy_time")


@lru_cache(maxsize=None)
def without_tests(source):
    """The code without strings, comments and `#[cfg(test)] mod x { .. }`."""
    code = strip(source)
    while match := re.search(r"#\[cfg\(test\)\]\s*mod\s+\w+\s*\{", code):
        depth, end = 1, match.end()
        while depth and end < len(code):
            depth += (code[end] == "{") - (code[end] == "}")
            end += 1
        code = code[:match.start()] + code[end:]
    return code


@lru_cache(maxsize=None)
def struct_fields(code):
    """Name of each struct and the types of its fields. Only the types: a field may have the name of a type."""
    structs = re.findall(r"\bstruct\s+(\w+)[^;{(]*(?:\{([^}]*)\}|\(([^;]*)\)\s*;)", code)
    return [(name, [*re.findall(r":\s*([^:].*)", fields), tuple_fields]) for name, fields, tuple_fields in structs]


@lru_cache(maxsize=None)
def types_on_heap(code):
    owner = r"\b(?:Box|Rc|Vec|VecDeque|BTreeMap|LinkedList|Arc)"
    return re.findall(owner + r"<((?:[^<>;=]|<[^<>]*>)*)>", code) + re.findall(
        owner + r"::(?:new|pin|from|leak)\(\s*((?:\w+::)*\w+(?:<[^>]*>)?(?:::\w+)?)", code) + re.findall(
        r"\bvec!\s*\[\s*((?:\w+::)*\w+)", code)


def check_heap_atomics(sources, errors):
    """Types with atomics belong in statics, or in memory that is internal for sure."""
    device = {label: without_tests(text) for label, text in sources.items() if not HOST_ONLY.match(label)}

    # A reference to such a type is harmless.
    def names(kinds):
        return re.compile(r"(?<!&)(?<!&'static )(?<!&'static mut )(?<!&mut )\b(?:Atomic[A-Z]\w*|" + "|".join(sorted(kinds)) + r")\b")

    kinds = set(ATOMIC_TYPES)
    structs = [struct for code in device.values() for struct in struct_fields(code)]
    while True:
        pattern = names(kinds)
        more = {name for name, fields in structs if name not in kinds and any(pattern.search(kind) for kind in fields)}
        if not more:
            break
        kinds |= more
    for label, code in device.items():
        if label in HEAP_ATOMIC_ALLOWED or EXEC.match(label):
            continue
        used = paths(code, ())
        if any(SHARED_POINTER.match(p) for p in used):
            errors.append(f"{label}: alloc::sync uses atomics, which do not work in PSRAM")
        # Also with its critical-section feature: that is only for chips without the instruction.
        if any(p.startswith("portable_atomic_util::") for p in used):
            errors.append(f"{label}: portable_atomic_util uses the same instruction as alloc::sync on the ESP32-S3")
        for kind in types_on_heap(code):
            if match := pattern.search(kind):
                errors.append(f"{label}: {match[0]} contains atomics and must not be on the heap, which can be PSRAM")


@lru_cache(maxsize=None)
def chips_and_statics(text):
    """The chip crates that a file names, and the name and type of its public statics."""
    source = strip(text)
    return sorted(set(CHIP_CRATE.findall(source))), re.findall(
        r"\bpub(?:\([^)]*\))?\s+static\s+(?:mut\s+)?(\w+)\s*:\s*([^=;]+)", source)


def still_to_convert(error):
    return error.endswith("threads belong to pm_hal::exec") and error.split(":")[0] in TO_CONVERT


def check_crates(files, errors):
    """The dependencies between the crates, and on Slint and the chip. Returns the directory of each crate."""
    crates = {}
    for path, text in files.items():
        if path.endswith("/Cargo.toml"):
            data = tomllib.loads(text)
            crates[data["package"]["name"]] = (posixpath.dirname(path), data)
    for name, (directory, data) in crates.items():
        tables = [data.get("dependencies", {})] + [t.get("dependencies", {}) for t in data.get("target", {}).values()]
        used = {dependency for table in tables for dependency in table}
        if name in CRATES:
            for dependency in sorted((used & set(crates)) - CRATES[name]):
                errors.append(f"{name}: undeclared dependency on {dependency}")
        elif name != "pubmote":
            errors.append(f"{name}: unknown crate, add it to CRATES in {Path(__file__).name}")
        if name not in SLINT and used & {"slint", "slint-build"}:
            errors.append(f"{name}: Slint belongs to {', '.join(sorted(SLINT))}")
        if name == "pm-core" and any(d.startswith("embassy-") for d in used):
            errors.append("pm-core: pure logic does not wait and has no clock, embassy does not belong here")
        if name not in HARDWARE:
            for dependency in sorted(d for d in used if d.startswith(("esp-", "esp32", "xtensa-"))):
                errors.append(f"{name}: chip crate {dependency} belongs to pm-hal")
        check_files_are_compiled(files, directory, errors)
    return {name: directory for name, (directory, _) in crates.items()}


def check(files):
    """`files` comes from `load`. Returns a list of problems."""
    errors = []
    names = {directory: name for name, directory in check_crates(files, errors).items()}
    sources = {path: text for path, text in files.items() if path.endswith(".rs")}
    check_tasks(sources, errors)
    check_heap_atomics(sources, errors)
    for label, text in sources.items():
        directory, relative = label.split("/src/", 1)
        name, used = names.get(directory), paths(text, tuple(module_of(relative)))
        chips, statics = chips_and_statics(text)
        if name not in HARDWARE:
            for chip in chips:
                errors.append(f"{label}: chip crate {chip} belongs to pm-hal")
        if label in LINKS:
            errors += [f"{label}: a link carries bytes and cannot use {p}" for p in sorted(used) if not LINK_MAY_USE.match(p)]
        if name == "pm-app" and label not in APP_WITH_SLINT and any(p.split("::")[0] in ("slint", "pm_ui") for p in used):
            errors.append(f"{label}: Slint access belongs to pm-screens")
        if name == "pm-screens" and relative.startswith("display/") and any(p.startswith("crate::screens") for p in used):
            errors.append(f"{label}: renderer must delegate screen lifecycle to navigation")
        for variable, kind in statics:
            if re.search(rf"\b(?:{PRIVATE_STATE})\b", kind):
                errors.append(f"{label}: settings/telemetry/connection state must remain private ({variable})")
    return errors


if __name__ == "__main__":
    found = check(load(Path(__file__).resolve().parents[2]))
    problems = [p for p in found if not still_to_convert(p)]
    for problem in problems:
        print(problem, file=sys.stderr)
    for problem in found:
        if still_to_convert(problem):
            print(f"still to convert: {problem}")
    if problems:
        sys.exit(1)
    print("Rust module boundaries: OK")
