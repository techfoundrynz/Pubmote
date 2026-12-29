"""tools/size_report.py on a small ELF made here, with the section names of ESP-IDF and of esp-hal."""
from pathlib import Path
import struct
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools"))
import size_report

PROGBITS, SYMTAB, STRTAB, NOBITS = 1, 2, 3, 8


def make_elf(sections, symbols=()):
    """sections: (name, address, size, type). symbols: (name, address, size, section index from 1)."""
    names, strings, body, headers = b"\0", b"\0", b"", [(0,) * 10]
    for name, address, size, kind in sections:
        headers.append((len(names), kind, 2, address, 52 + len(body), size, 0, 0, 1, 0))
        names += name.encode() + b"\0"
        body += b"" if kind == NOBITS else bytes(size)
    table = bytes(16)
    for name, address, size, section in symbols:
        table += struct.pack("<IIIBBH", len(strings), address, size, 1, 0, section)
        strings += name.encode() + b"\0"
    for name, kind, content, link in ((".symtab", SYMTAB, table, len(headers) + 1), (".strtab", STRTAB, strings, 0)):
        headers.append((len(names), kind, 0, 0, 52 + len(body), len(content), link, 0, 1, 16))
        names += name.encode() + b"\0"
        body += content
    headers.append((len(names), STRTAB, 0, 0, 52 + len(body), len(names) + 10, 0, 0, 1, 0))
    body += names + b".shstrtab\0"
    header = b"\x7fELF\x01\x01\x01" + bytes(9) + struct.pack(
        "<HHIIIIIHHHHHH", 2, 94, 1, 0, 0, 52 + len(body), 0, 52, 32, 0, 40, len(headers), len(headers) - 1)
    return header + body + b"".join(struct.pack("<10I", *h) for h in headers)


class SizeReportTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.path = Path(directory.name) / "firmware.elf"

    def read(self, *args):
        self.path.write_bytes(make_elf(*args))
        return size_report.read_elf(self.path)

    def test_esp_idf_sections(self):
        sections, _ = self.read([
            (".iram0.text", 0x40378000, 100, PROGBITS), (".dram0.dummy", 0x3FC88000, 100, NOBITS),
            (".dram0.data", 0x3FC88064, 20, PROGBITS), (".dram0.bss", 0x3FC88078, 30, NOBITS),
            (".flash.text", 0x42000020, 400, PROGBITS), (".flash_rodata_dummy", 0x3C000020, 400, NOBITS),
            (".flash.rodata", 0x3C010020, 50, PROGBITS), (".ext_ram.bss", 0x3C100000, 60, NOBITS),
            (".rtc.text", 0x600FE000, 7, PROGBITS), (".rtc.data", 0x50000200, 8, PROGBITS)])
        self.assertEqual(size_report.totals(sections), {
            "flash code": 400, "flash data": 50, "IRAM": 100, "DRAM data": 20, "DRAM bss": 30, "heap arenas": 0, "stack": 0,
            "PSRAM bss": 60, "RTC fast": 7, "RTC slow": 8})
        self.assertEqual(size_report.static_end(sections), 0x3FC88096)

    def test_esp_hal_sections_keep_the_stack_apart(self):
        sections, _ = self.read([
            (".rwtext", 0x40378400, 10, PROGBITS), (".rwdata_dummy", 0x3FC88000, 10, NOBITS),
            (".data", 0x3FC8800C, 4, PROGBITS), (".bss", 0x3FC88010, 16, NOBITS), (".stack", 0x3FC88020, 9000, NOBITS)])
        use = size_report.totals(sections)
        self.assertEqual((use["IRAM"], use["DRAM data"], use["DRAM bss"], use["stack"]), (10, 4, 16, 9000))

    def test_heap_arenas_are_not_static_use(self):
        sections, symbols = self.read([(".bss", 0x3FC88000, 0x9000, NOBITS)], [
            ("_RNvNtNtCsle4iua98Uv1_6pm_hal3esp4boot9HEAP_DRAM", 0x3FC88000, 0x8000, 1), ("counter", 0x3FC90000, 4, 1)])
        use = size_report.totals(sections, symbols)
        self.assertEqual((use["heap arenas"], use["DRAM bss"]), (0x8000, 0x1000))
        self.assertEqual(sum(row["DRAM bss"] for row in size_report.by_crate(symbols, sections).values()), 4)

    def test_symbols_are_grouped_by_crate_and_folded_functions_count_once(self):
        sections, symbols = self.read([(".flash.text", 0x42000020, 100, PROGBITS)], [
            ("_RNvNtCs7lE3J_6pm_app6remote4init", 0x42000020, 10, 1), ("_ZN6pm_app4main17h0123456789abcdefE", 0x4200002A, 5, 1),
            ("_ZN6pm_hal4same17h0123456789abcdefE", 0x4200002A, 5, 1),
            ("_ZN56_$LT$slint..Window$u20$as$u20$core..fmt..Debug$GT$3fmt17hE", 0x42000030, 3, 1), ("ieee80211_send", 0x42000040, 2, 1)])
        use = {name: row["flash code"] for name, row in size_report.by_crate(symbols, sections).items()}
        self.assertEqual(use, {"pm_app": 15, "slint": 3, "(no Rust name: C, asm, blobs, statics with a C name)": 2})

    def test_map_is_read_per_library(self):
        sections, _ = self.read([(".dram0.bss", 0x3FC88000, 0x40, NOBITS)])
        map_file = self.path.with_suffix(".map")
        map_file.write_text("LOAD /x/libnever.a\nLinker script and memory map\n"
                            " .bss.short     0x3fc88000       0x10 /x/libbt.a(host.c.obj)\n"
                            " .bss.a_very_long_section_name\n                0x3fc88010       0x20 C:\\x\\liblog.a(log.c.obj)\n"
                            " *fill*         0x3fc88030        0x4 \n .bss.gone      0x00000000       0x99 /x/libbt.a(host.c.obj)\n",
                            encoding="utf-8")
        use = {name: row["DRAM bss"] for name, row in size_report.by_library(map_file, sections).items()}
        self.assertEqual(use, {"libbt.a": 16, "liblog.a": 32, "(padding)": 4})


if __name__ == "__main__":
    unittest.main()
