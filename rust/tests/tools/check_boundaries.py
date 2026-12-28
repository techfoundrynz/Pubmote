#!/usr/bin/env python3
"""Check the module boundaries of the Rust crates. Counterpart of scripts/check_firmware_boundaries.py.

Cargo already rejects dependency cycles between crates, and Rust keeps private state private. This
checks the rules that neither of them knows: which crate may touch the hardware, which part of the
application may use which other part, and that every source file is really compiled.
"""
from pathlib import Path
import os
import re
import sys
import tomllib

# First-party crates each crate may use: the layers of docs/ARCHITECTURE.md, lowest first.
_BASE = {"pm-board", "pm-core", "pm-hal"}
_SETTINGS = _BASE | {"pm-storage", "pm-settings"}
_SERVICES = _SETTINGS | {"pm-drivers", "pm-control", "pm-net"}
_SCREENS = _SERVICES | {"pm-services", "pm-lua", "pm-ui"}
CRATES = {
    "pm-board": set(),
    "pm-core": {"pm-board"},
    "pm-hal": {"pm-board", "pm-core"},
    "pm-drivers": _BASE,
    "pm-storage": _BASE,
    "pm-settings": _BASE | {"pm-storage"},
    "pm-control": _SETTINGS | {"pm-drivers"},
    "pm-net": _SETTINGS,  # Not pm-control: updates must not touch the control path
    "pm-services": _SERVICES,
    "pm-lua": {"pm-core"},
    "pm-ui": {"pm-board"},
    "pm-screens": _SCREENS,
    "pm-app": _SCREENS | {"pm-screens"},
}
SLINT = {"pm-ui", "pm-screens", "pm-app"}  # Only these may depend on Slint
# Only these may name the chip crates.
HARDWARE = {"pm-hal", "pubmote"}
CHIP_CRATE = re.compile(r"\b(esp_(?!err\b|now\b)[a-z_]+|xtensa_lx\w*|esp32s3)::")

# The control path. Its delays must count ticks like FreeRTOS does, so embassy's timers are not allowed.
CONTROL_CRATE = "crates/control/src/"
# The Bluetooth host manages its connection with the timers of its library, as NimBLE did.
BLE = CONTROL_CRATE + "comms_ble.rs"
CONTROL_FILES = {"remote/connection.rs", "remote/input_router.rs", "remote/pairing.rs", "remote/receiver.rs",
                 "remote/remoteinputs.rs", "remote/transmitter.rs", "modules/comms.rs", "modules/espnow.rs"}
EMBASSY_TIMER = re.compile(r"^embassy_time::(Timer|Ticker|\*)")
# The button is in the same file as the stick. It was sampled from an esp_timer, which is not bound to ticks.
BUTTON_FILE = "remote/remoteinputs.rs"
STICK_LOOP = re.compile(r"\basync fn sample_stick\b.*?\n\}", re.S)
# Threads are made in one place, and async tasks are started in one place.
# The host clock wakes the tasks from a thread, as the timer interrupt does on the device.
EXEC = re.compile(r"^crates/hal/src/((esp|host)/exec(\.rs|/.*)|host/time\.rs)$")
TASKS = "crates/app/src/tasks.rs"
BOOT = "crates/app/src/boot.rs"  # Its jobs are part of the start and end with it
THREAD = re.compile(r"\bthread::(?:spawn|scope|Builder)\b|\bThreadSpawner\b|\bPsramStack\b|\btask::spawn\b|\bxTaskCreate\w*")
# Files that were written before the change to async tasks. Remove a line once its file is converted.
TO_CONVERT = {
    "crates/app/src/modules/comms_ble.rs", "crates/hal/src/ble_host.rs", "crates/hal/src/esp/boot.rs",
    "crates/hal/src/esp/task.rs", "crates/hal/src/esp/timer.rs", "crates/hal/src/host/task.rs",
    "crates/hal/src/host/timer.rs",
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
HOST_ONLY = re.compile(r"^crates/(?:hal/src/host/|app/src/display/ui_fake\.rs$|simulator/)")

# Component of each file in crates/app/src/modules, and what a component may use. This is the
# REQUIRES and PRIV_REQUIRES graph of firmware/modules. `json` stands in for the cJSON component.
COMPONENT = {
    "charge_estimator": "charge_estimator",
    "input_types": "config", "settings_types": "config", "telemetry_types": "config",
    "game_store": "game_store",
    "update_client": "update_client",
    "protocol": "protocol",
    "settings_state": "settings_state",
    "settings_store": "settings_store",
    "stats": "telemetry",
    "comms": "transport", "comms_ble": "transport", "espnow": "transport",
    "callback_registry": "support", "conversion_utils": "support", "diagnostic_log": "support",
    "log_ring": "support", "number_utils": "support", "vesc_utils": "support",
    "json": "json",
}
REQUIRES = {
    "charge_estimator": set(), "config": set(), "json": set(),
    "game_store": {"json"},
    "update_client": {"config", "json"},
    "protocol": {"config"},
    "settings_state": {"config"},
    "settings_store": set(),
    "support": {"config"},
    # Two more than in C++: the type of a MAC address lives in config, the type of a callback in support.
    "transport": {"support", "config"},
    "telemetry": {"config", "support"},
}
# Outside ui/ and screens/, Slint belongs to the renderer and to ui_operation. The renderer was one
# file in C++ (slint_display.cpp) and is several here, so the drivers next to it are listed instead.
DRIVERS = {"display/panel.rs", "display/touch.rs", "display/sh8601.rs", "display/gc9a01.rs"}
# State that other files may only reach through functions of its owner.
PRIVATE_STATE = "ConnectionState|PairingState|RemoteStats|DeviceSettings|CalibrationSettings|InputPinSettings|ImuCalibrationSettings|PairingSettings"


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


def check_files_are_compiled(root, crate, errors):
    """Every source file must be reachable through `mod` lines, or Cargo ignores it silently."""
    source = crate / "src"
    seen = set()

    def new(path):
        return path.is_file() and os.path.normpath(path) not in seen

    def visit(path):
        seen.add(os.path.normpath(path))
        directory = path.parent if path.name in ("lib.rs", "main.rs", "mod.rs") else path.parent / path.stem
        text = path.read_text(encoding="utf-8")
        code = strip(text)
        for name in re.findall(r"\bmod\s+(\w+)\s*;", code):
            custom = re.search(r'#\[(?:cfg_attr\([^"]*|)path\s*=\s*"([^"]+)"\)?\]\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+' + name + r"\s*;", text)
            options = [path.parent / custom[1]] if custom else [directory / f"{name}.rs", directory / name / "mod.rs"]
            for option in options:
                if new(option):
                    visit(option)
        # `#[cfg_attr(..., path = "...")] mod x;` can name several files.
        for name in re.findall(r'\bpath\s*=\s*"([^"]+\.rs)"', text):
            option = path.parent / name
            if new(option):
                visit(option)
        for name in re.findall(r'\binclude!\(\s*"([^"]+\.rs)"', text):
            seen.add(os.path.normpath(path.parent / name))

    for name in ("lib.rs", "main.rs"):
        if (source / name).is_file():
            visit(source / name)
    for path in sorted(source.rglob("*.rs")):
        if os.path.normpath(path) not in seen and "bin" not in path.relative_to(source).parts:
            errors.append(f"{path.relative_to(root).as_posix()}: file is not part of the crate, no `mod` line leads to it")


def check_tasks(root, errors):
    """Who may make threads and start tasks, and which timers the control path may use."""
    for path in sorted((root / "crates").glob("*/src/**/*.rs")):
        label = path.relative_to(root).as_posix()
        source = strip(path.read_text(encoding="utf-8"))
        used = paths(source, [])
        if not EXEC.match(label):
            # The update runs on a thread that pm_hal::exec makes. Its stack is a static in PSRAM.
            if label != "crates/net/src/update.rs" and (THREAD.search(source) or any(THREAD.search(p) for p in used)):
                errors.append(f"{label}: threads belong to pm_hal::exec")
            # On top of that, pm-hal may start its own driver tasks.
            starts = re.search(r"#\[\s*(?:embassy_executor::)?task\b", source) or re.search(r"\bexec::spawn\b", source) or any(
                p.startswith("pm_hal::exec::spawn") for p in used)
            if starts and label not in (TASKS, BOOT) and not label.startswith("crates/hal/"):
                errors.append(f"{label}: tasks are started in {TASKS} only")
        control = label.startswith(CONTROL_CRATE) or label.removeprefix("crates/app/src/") in CONTROL_FILES
        if label.endswith("/" + BUTTON_FILE) or label == CONTROL_CRATE + Path(BUTTON_FILE).name:
            stick = STICK_LOOP.search(source)
            if not stick:
                errors.append(f"{label}: cannot find sample_stick, whose delay must count ticks")
            elif re.search(r"\b(?:Timer|Ticker|with_timeout|embassy_time)\b", stick[0]):
                errors.append(f"{label}: the stick waits with pm_hal::time, not with embassy_time")
        elif control and label != BLE and any(EMBASSY_TIMER.match(p) for p in used):
            errors.append(f"{label}: the control path waits with pm_hal::time, not with embassy_time")


def without_tests(code):
    """Cut out `#[cfg(test)] mod x { .. }`. `code` has no strings or comments."""
    while match := re.search(r"#\[cfg\(test\)\]\s*mod\s+\w+\s*\{", code):
        depth, end = 1, match.end()
        while depth and end < len(code):
            depth += (code[end] == "{") - (code[end] == "}")
            end += 1
        code = code[:match.start()] + code[end:]
    return code


def check_heap_atomics(root, errors):
    """Types with atomics belong in statics, or in memory that is internal for sure."""
    sources = {}
    for path in sorted((root / "crates").glob("*/src/**/*.rs")):
        label = path.relative_to(root).as_posix()
        if not HOST_ONLY.match(label):
            sources[label] = without_tests(strip(path.read_text(encoding="utf-8")))

    # A reference to such a type is harmless.
    def names(kinds):
        return re.compile(r"(?<!&)(?<!&'static )(?<!&'static mut )(?<!&mut )\b(?:Atomic[A-Z]\w*|" + "|".join(sorted(kinds)) + r")\b")

    kinds = set(ATOMIC_TYPES)
    structs = [item for code in sources.values()
               for item in re.findall(r"\bstruct\s+(\w+)[^;{(]*(?:\{([^}]*)\}|\(([^;]*)\)\s*;)", code)]
    while True:
        pattern = names(kinds)
        # Look only at the types of the fields: a field may have the name of a type.
        more = {name for name, fields, tuple_fields in structs
                if any(pattern.search(kind) for kind in [*re.findall(r":\s*([^:].*)", fields), tuple_fields])} - kinds
        if not more:
            break
        kinds |= more
    pattern = names(kinds)
    owner = r"\b(?:Box|Rc|Vec|VecDeque|BTreeMap|LinkedList|Arc)"
    for label, code in sources.items():
        if label in HEAP_ATOMIC_ALLOWED or EXEC.match(label):
            continue
        used = paths(code, [])
        if any(SHARED_POINTER.match(p) for p in used):
            errors.append(f"{label}: alloc::sync uses atomics, which do not work in PSRAM")
        # Also with its critical-section feature: that is only for chips without the instruction.
        if any(p.startswith("portable_atomic_util::") for p in used):
            errors.append(f"{label}: portable_atomic_util uses the same instruction as alloc::sync on the ESP32-S3")
        for kind in re.findall(owner + r"<((?:[^<>;=]|<[^<>]*>)*)>", code) + re.findall(
                owner + r"::(?:new|pin|from|leak)\(\s*((?:\w+::)*\w+(?:<[^>]*>)?(?:::\w+)?)", code) + re.findall(
                r"\bvec!\s*\[\s*((?:\w+::)*\w+)", code):
            if match := pattern.search(kind):
                errors.append(f"{label}: {match[0]} contains atomics and must not be on the heap, which can be PSRAM")


def still_to_convert(error):
    return error.endswith("threads belong to pm_hal::exec") and error.split(":")[0] in TO_CONVERT


def check(root):
    """`root` is the `rust` directory. Returns a list of problems."""
    errors = []
    crates = {}
    for manifest in sorted((root / "crates").glob("*/Cargo.toml")):
        data = tomllib.loads(manifest.read_text(encoding="utf-8"))
        crates[data["package"]["name"]] = (manifest.parent, data)

    for name, (path, data) in crates.items():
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
        check_files_are_compiled(root, path, errors)
        if name not in HARDWARE:
            for dependency in sorted(d for d in used if d.startswith(("esp-", "esp32", "xtensa-"))):
                errors.append(f"{name}: chip crate {dependency} belongs to pm-hal")
            for source in sorted((path / "src").rglob("*.rs")):
                for chip in sorted(set(CHIP_CRATE.findall(strip(source.read_text(encoding="utf-8"))))):
                    errors.append(f"{source.relative_to(root).as_posix()}: chip crate {chip} belongs to pm-hal")

    check_tasks(root, errors)
    check_heap_atomics(root, errors)

    visited, active = set(), []

    def visit(component):
        if component in active:
            errors.append("component cycle: " + " -> ".join([*active, component]))
        elif component not in visited:
            active.append(component)
            for dependency in sorted(REQUIRES.get(component, ())):
                visit(dependency)
            active.pop()
            visited.add(component)

    for component in sorted(REQUIRES):
        visit(component)

    if "pm-app" not in crates:
        return errors
    app = crates["pm-app"][0] / "src"
    for path in sorted(app.rglob("*.rs")):
        relative = path.relative_to(app).as_posix()
        label = f"{path.relative_to(root).as_posix()}"
        source = path.read_text(encoding="utf-8")
        used = paths(source, module_of(relative))
        first = {p.split("::")[1] for p in used if p.startswith("crate::") and p.count("::")}
        area = relative.split("/")[0]
        if area == "modules" and path.name != "mod.rs":
            component = COMPONENT.get(path.stem)
            if component is None:
                errors.append(f"{label}: unknown module, add it to COMPONENT in {Path(__file__).name}")
                continue
            for target in sorted(p for p in used if p.startswith("crate::")):
                parts = target.split("::")
                if parts[1] == "modules":
                    owner = COMPONENT.get(parts[2]) if len(parts) > 2 else None
                    if owner and owner != component and owner not in REQUIRES[component]:
                        errors.append(f"{label}: undeclared dependency on {owner} ({target})")
                elif parts[1] in {"charge", "display", "haptic", "imu", "remote", "screens", "ui", "utilities"}:
                    errors.append(f"{label}: extracted module uses application ({target})")
        slint = any(p.split("::")[0] in ("slint", "pm_ui") for p in used)
        ui_owner = area in ("ui", "screens") or relative == "utilities/ui_operation.rs" or (
            area == "display" and relative not in DRIVERS)
        if slint and not ui_owner:
            errors.append(f"{label}: Slint access belongs to UI adapters")
        if area == "remote" and "screens" in first:
            errors.append(f"{label}: workers must use UI adapters, not screen implementations")
        if relative in DRIVERS and first & {"ui", "screens"}:
            errors.append(f"{label}: panel hardware cannot depend on presentation")
        if area == "display" and relative not in DRIVERS and "screens" in first:
            errors.append(f"{label}: renderer must delegate screen lifecycle to navigation")
        for name, kind in re.findall(r"\bpub(?:\([^)]*\))?\s+static\s+(?:mut\s+)?(\w+)\s*:\s*([^=;]+)", strip(source)):
            if re.search(rf"\b(?:{PRIVATE_STATE})\b", kind):
                errors.append(f"{label}: settings/telemetry/connection state must remain private ({name})")
    return errors


if __name__ == "__main__":
    found = check(Path(__file__).resolve().parents[2])
    problems = [p for p in found if not still_to_convert(p)]
    for problem in problems:
        print(problem, file=sys.stderr)
    for problem in found:
        if still_to_convert(problem):
            print(f"still to convert: {problem}")
    if problems:
        sys.exit(1)
    print("Rust module boundaries: OK")
