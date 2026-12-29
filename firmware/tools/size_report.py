#!/usr/bin/env python3
"""Flash and RAM use of a firmware ELF, for the C++ and the Rust firmware alike.

    python firmware/tools/size_report.py pubmote.elf
    python firmware/tools/size_report.py firmware.elf --map PubRemote.map --top 25
    python firmware/tools/size_report.py pubmote.elf --compare firmware.elf --markdown

Sections are sorted by address, not by name, because ESP-IDF and esp-hal name them
differently. With --map (GNU ld) the use is listed per library. Without it, per crate,
from the symbol names: link-time optimisation merges all Rust objects, so a map of the
Rust build cannot tell the crates apart.
"""
import argparse
from collections import defaultdict
from pathlib import Path
import re
import struct
import sys

# ESP32-S3 technical reference manual, table "Memory mapping".
REGIONS = [
    ("flash code", 0x42000000, 0x44000000),
    ("flash data", 0x3C000000, 0x3E000000),
    ("IRAM", 0x40370000, 0x403E0000),
    ("DRAM", 0x3FC88000, 0x3FD00000),
    ("RTC fast", 0x600FE000, 0x60100000),
    ("RTC slow", 0x50000000, 0x50002000),
]
CLASSES = ["flash code", "flash data", "IRAM", "DRAM data", "DRAM bss", "heap arenas", "stack", "PSRAM bss", "RTC fast", "RTC slow"]
STATIC = ("IRAM", "DRAM data", "DRAM bss")


# The Rust firmware gives its heap internal RAM through statics with these names (hal/src/esp/boot.rs).
# They are free memory, not memory in use. ESP-IDF finds the free RAM at run time instead.
HEAP_ARENA = re.compile(r"_RN.*\d+HEAP_[A-Z0-9_]+$")


def region(address):
    return next((name for name, low, high in REGIONS if low <= address < high), None)


def classify(name, address, nobits):
    """Kind of memory a section uses, or None for one that takes none."""
    # Address gaps: the same RAM or the same MMU pages seen through the other bus.
    if "dummy" in name or "noload" in name or name.endswith("_gap"):
        return None
    where = region(address)
    if where == "DRAM":
        # esp-hal gives all unused DRAM of the first core to one section.
        return "stack" if name.startswith(".stack") else "DRAM bss" if nobits else "DRAM data"
    if where == "flash data" and nobits:
        return "PSRAM bss"
    return where


def read_elf(path):
    """Allocated sections as (name, address, size, nobits), and sized symbols as (name, address, size)."""
    data = Path(path).read_bytes()
    if data[:6] != b"\x7fELF\x01\x01":
        raise ValueError(f"{path} is not a 32-bit little-endian ELF")
    offset, = struct.unpack_from("<I", data, 32)
    entry, count, names = struct.unpack_from("<HHH", data, 46)
    headers = [struct.unpack_from("<10I", data, offset + i * entry) for i in range(count)]

    def text(table, position):
        start = headers[table][4] + position
        return data[start:data.index(b"\0", start)].decode("utf-8", "replace")

    sections = [(text(names, h[0]), h[3], h[5], h[1] == 8) for h in headers if h[2] & 2 and h[5]]
    symbols = []
    for h in headers:
        if h[1] != 2:
            continue
        for at in range(h[4], h[4] + h[5], 16):
            name, address, size, info, _, section = struct.unpack_from("<IIIBBH", data, at)
            if size and info & 15 in (1, 2) and 0 < section < count:
                symbols.append((text(h[6], name), address, size))
    return sections, symbols


def totals(sections, symbols=()):
    result = dict.fromkeys(CLASSES, 0)
    for name, address, size, nobits in sections:
        kind = classify(name, address, nobits)
        if kind:
            result[kind] += size
    arenas = sum(size for name, address, size in symbols if HEAP_ARENA.match(name) and region(address) == "DRAM")
    result["heap arenas"] = arenas
    result["DRAM bss"] -= arenas
    return result


def static_end(sections):
    """First DRAM address after .data and .bss. In the C++ firmware the heap starts here."""
    return max((address + size for name, address, size, nobits in sections
                if classify(name, address, nobits) in ("DRAM data", "DRAM bss")), default=0)


def kind_at(sections):
    ranges = [(address, address + size, classify(name, address, nobits)) for name, address, size, nobits in sections]
    ranges = [r for r in ranges if r[2]]
    return lambda address: next((kind for low, high, kind in ranges if low <= address < high), None)


def library(path):
    """'.../libbt.a(ble_hs.c.obj)' -> 'libbt.a'; a loose object -> its file name."""
    match = re.search(r"([^/\\]+\.(?:a|rlib))\(", path)
    return match[1] if match else re.split(r"[/\\]", path.strip())[-1]


def by_library(map_path, sections):
    kind = kind_at(sections)
    use = defaultdict(lambda: defaultdict(int))
    # A long section name stands alone and the numbers follow on the next line.
    pattern = re.compile(r"^ (?:\*fill\*|[.\w$*]\S*)?\s+0x([0-9a-f]+)\s+0x([0-9a-f]+)(?:\s+(\S.*?))?\s*$")
    started = False
    with open(map_path, encoding="utf-8", errors="replace") as lines:
        for line in lines:
            started = started or line.startswith("Linker script and memory map")
            match = started and pattern.match(line.rstrip("\n"))
            if not match or not int(match[2], 16):
                continue
            path = match[3]
            fill = line.startswith(" *fill*")
            if not fill and not (path and re.search(r"\.(?:o|obj|a|rlib)\b", path)):
                continue
            where = kind(int(match[1], 16))
            if where:
                use["(padding)" if fill else library(path)][where] += int(match[2], 16)
    return use


def crate(symbol):
    """Crate of a mangled Rust name; everything else is C, assembly or a vendor blob."""
    if symbol.startswith("_R"):
        match = re.search(r"C(?:s[0-9A-Za-z]*_)?(\d+)_?", symbol)
        if match:
            return symbol[match.end():match.end() + int(match[1])]
    match = re.match(r"_ZN(\d+)", symbol)
    if match:
        part = symbol[match.end():match.end() + int(match[1])]
        # "<impl Trait for Type>" is written as _$LT$...; its first path names the crate.
        inner = re.search(r"([a-z][a-z0-9_]*)\.\.", part) if part.startswith(("_$", "$")) else None
        return inner[1] if inner else "core" if part.startswith(("_$", "$")) else part
    return "(no Rust name: C, asm, blobs, statics with a C name)"


def by_crate(symbols, sections):
    kind = kind_at(sections)
    use = defaultdict(lambda: defaultdict(int))
    seen = set()
    for name, address, size in symbols:
        if HEAP_ARENA.match(name):
            continue
        # Identical functions are folded: several names, one address.
        if (address, size) in seen:
            continue
        seen.add((address, size))
        where = kind(address)
        if where:
            use[crate(name)][where] += size
    return use


def table(headings, rows, markdown):
    rows = [[f"{c:,}" if isinstance(c, int) else c for c in row] for row in rows]
    if markdown:
        print("| " + " | ".join(headings) + " |")
        print("| --- |" + " ---: |" * (len(headings) - 1))
        for row in rows:
            print("| " + " | ".join(row) + " |")
    else:
        widths = [max(len(r[i]) for r in [headings, *rows]) for i in range(len(headings))]
        for row in [headings, *rows]:
            print("  ".join(c.ljust(w) if i == 0 else c.rjust(w) for i, (c, w) in enumerate(zip(row, widths))))
    print()


def summary_rows(sections, symbols):
    use = totals(sections, symbols)
    rows = [(name, use[name]) for name in CLASSES]
    rows.append(("static internal RAM (IRAM + DRAM data + DRAM bss)", sum(use[k] for k in STATIC)))
    # What the application image carries: everything with contents, without headers and padding.
    rows.append(("image contents", sum(s[2] for s in sections if not s[3] and classify(s[0], s[1], s[3]))))
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("elf")
    parser.add_argument("--map", help="GNU ld map file of the same build, for a list per library")
    parser.add_argument("--compare", metavar="ELF", help="older build to compare with")
    parser.add_argument("--top", type=int, default=20, help="libraries or crates to list (0: none)")
    parser.add_argument("--sections", action="store_true", help="also list the sections")
    parser.add_argument("--markdown", action="store_true")
    args = parser.parse_args()

    sections, symbols = read_elf(args.elf)
    rows = summary_rows(sections, symbols)
    if args.compare:
        old = dict(summary_rows(*read_elf(args.compare)))
        table(["Memory (bytes)", "before", "now", "change"],
              [(name, old[name], size, f"{size - old[name]:+,}") for name, size in rows], args.markdown)
    else:
        table(["Memory", "bytes"], rows, args.markdown)
    print(f"End of .data and .bss: {static_end(sections):#x}\n")

    if args.sections:
        table(["Section", "address", "bytes", "kind"],
              [(n, f"{a:#x}", s, classify(n, a, z) or "-") for n, a, s, z in sections], args.markdown)
    if args.top:
        use = by_library(args.map, sections) if args.map else by_crate(symbols, sections)
        ram = lambda item: sum(item[1][k] for k in STATIC)
        flash = lambda item: item[1]["flash code"] + item[1]["flash data"]
        listed = sorted(use.items(), key=lambda item: (-ram(item), -flash(item)))[:args.top]
        table(["Library" if args.map else "Crate", "IRAM", "data", "bss", "internal RAM", "flash"],
              [(n, u["IRAM"], u["DRAM data"], u["DRAM bss"], ram((n, u)), flash((n, u))) for n, u in listed], args.markdown)
        found = {k: sum(u[k] for u in use.values()) for k in CLASSES}
        real = dict(rows)
        print("Attributed: " + ", ".join(f"{k} {found[k]:,} of {real[k]:,}" for k in ("flash code", "flash data", *STATIC)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
