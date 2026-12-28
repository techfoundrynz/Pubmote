#!/usr/bin/env python3
"""Check the module boundaries of the Rust crates. Counterpart of scripts/check_firmware_boundaries.py.

Cargo already rejects dependency cycles between crates, and Rust keeps private state private. This
checks the rules that neither of them knows: which crate may touch the hardware, which part of the
application may use which other part, and that every source file is really compiled.
"""
from pathlib import Path
import re
import sys
import tomllib

# First-party crates each crate may use.
CRATES = {
    "pm-board": set(),
    "pm-hal": {"pm-board"},
    "pm-ui": {"pm-board"},
    "pm-lua": set(),  # Binding to the Lua interpreter
    "pm-app": {"pm-board", "pm-hal", "pm-ui", "pm-lua"},
}
# Only these may name the chip crates.
HARDWARE = {"pm-hal", "pubmote"}
CHIP_CRATE = re.compile(r"\b(esp_(?!err\b|now\b)[a-z_]+|xtensa_lx\w*|esp32s3)::")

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

    def visit(path):
        seen.add(path)
        directory = path.parent if path.name in ("lib.rs", "main.rs", "mod.rs") else path.parent / path.stem
        text = path.read_text(encoding="utf-8")
        code = strip(text)
        for name in re.findall(r"\bmod\s+(\w+)\s*;", code):
            custom = re.search(r'#\[(?:cfg_attr\([^"]*|)path\s*=\s*"([^"]+)"\)?\]\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+' + name + r"\s*;", text)
            options = [path.parent / custom[1]] if custom else [directory / f"{name}.rs", directory / name / "mod.rs"]
            for option in options:
                if option.is_file() and option.resolve() not in {p.resolve() for p in seen}:
                    visit(option)
        # `#[cfg_attr(..., path = "...")] mod x;` can name several files.
        for name in re.findall(r'\bpath\s*=\s*"([^"]+\.rs)"', text):
            option = path.parent / name
            if option.is_file() and option.resolve() not in {p.resolve() for p in seen}:
                visit(option)
        for name in re.findall(r'\binclude!\(\s*"([^"]+\.rs)"', text):
            seen.add(path.parent / name)

    for name in ("lib.rs", "main.rs"):
        if (source / name).is_file():
            visit(source / name)
    reached = {p.resolve() for p in seen}
    for path in sorted(source.rglob("*.rs")):
        if path.resolve() not in reached and "bin" not in path.relative_to(source).parts:
            errors.append(f"{path.relative_to(root).as_posix()}: file is not part of the crate, no `mod` line leads to it")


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
        check_files_are_compiled(root, path, errors)
        if name not in HARDWARE:
            for dependency in sorted(d for d in used if d.startswith(("esp-", "esp32", "xtensa-"))):
                errors.append(f"{name}: chip crate {dependency} belongs to pm-hal")
            for source in sorted((path / "src").rglob("*.rs")):
                for chip in sorted(set(CHIP_CRATE.findall(strip(source.read_text(encoding="utf-8"))))):
                    errors.append(f"{source.relative_to(root).as_posix()}: chip crate {chip} belongs to pm-hal")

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
    problems = check(Path(__file__).resolve().parents[2])
    for problem in problems:
        print(problem, file=sys.stderr)
    if problems:
        sys.exit(1)
    print("Rust module boundaries: OK")
