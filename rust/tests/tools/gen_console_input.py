"""Writes the command table of the C firmware and the input of gen_console_golden."""
import json
import random
import re
import sys
from pathlib import Path

root, table_path, golden_path = Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3])
sources = [root / "firmware/src/remote/console.c", root / "firmware/modules/game_store/src/game_store.c"]
literal = r'((?:\s*"(?:[^"\\]|\\.)*")+)'
commands = []
for source in sources:
    text = source.read_text(encoding="utf-8")
    for name, help_text in re.findall(r"\.command = " + literal + r",\s*\.help = " + literal, text):
        join = lambda parts: "".join(json.loads(p) for p in re.findall(r'"(?:[^"\\]|\\.)*"', parts))
        commands.append((join(name), join(help_text)))
# console_start() registers them in this order, not in file order.
start = sources[0].read_text(encoding="utf-8").split("static void console_start", 1)[1]
order = re.findall(r"^  register_(\w+)_command\(\);|^  (game_store_register_console)\(\);", start, re.M)
renamed = {"get_settings": "settings"}
order = [renamed.get(a, a) if a else "game" for a, _ in order]
commands.sort(key=lambda command: order.index(command[0]))
assert [name for name, _ in commands] == order
golden_path.parent.mkdir(parents=True, exist_ok=True)
with golden_path.open("w", encoding="utf-8", newline="\n") as out:
    for name, help_text in commands:
        out.write(f"{name} {help_text.encode().hex()}\n")
# Longer texts and hints than the firmware has today, for the word wrap.
extra = [
    ("wrap", "word " * 40 + "x" * 100 + " tail"),
    ("lines", "first\n\nsecond line that is long enough to be wrapped somewhere near the right margin\n  end\n"),
    ("empty", ""),
    ("hidden", None),
]
quote = lambda s: "NULL" if s is None else json.dumps(s)
table_path.write_text("".join(f"COMMAND({quote(n)}, {quote(h)})\n" for n, h in commands + extra), encoding="utf-8")

emit = lambda kind, data: print(kind, (data if isinstance(data, bytes) else data.encode()).hex() or "00")
for line in [
    "help", "help help", "help version", "help lines", "help wrap", "help empty", "help hidden", "help nothing",
    "help -v 0", "help -v 1", "help -v 2", "help -v0", "help -v -1", "help -v x", "help -v 0x1", "help -v 0b0",
    "help -v 1k", "help -v 0KB", "help -v 1x", "help -v", "help --verbose", "help --verbose=0", "help --verbose 1",
    "help --verb=0", "help --v=0", "help --nope", "help --nope=1", "help -x", "help -xv0", "help -vv", "help a b", "help a b c d",
    "help -v 1 -v 0", "help -v 1 -v 0 -v 1", "help version -v 0", "help -- -v", "help -", "help \"\"", "help --verbose=",
    # "long" has 32 bits on the device, so numbers beyond that are not recorded here.
    "help a b c", "help \"\" x", "help -xv", "help a -v", "help -v \"\"", "help -v 0o1", "help -v 0X0", "help -v +1", "help -v 1MB", "help -v 1GB", "help -v \" 1\"",
    "help version extra", "help -v x a b", "help -x -y -z", "help -v 1.5",
    "", " ", "nothing", "version", "version a", "version a b", "Version", "version \"a b\" c\\ d", "\"version\"", "\\",
    "settings 0123", "versionx", "\"\"", "\"\" x",
]:
    emit("r", line + "\r")
emit("r", b"versoi\x08\x7fion\n")
emit("r", b"\x08\x7f\x08version\n")
emit("r", b"ver\tsion\x1b[Aa\x01\n")
emit("r", "version \u00e9\u4e2d\n")
emit("r", b"version \x80\xff~\n")
emit("r", b"version 1\r\nversion 2\r\n\r\n")
emit("r", b"unfinished")
emit("r", b"version " + b"x" * 2100 + b"\nversion\n")
emit("r", b"version " + b"\"a\\\"b\" " * 40 + b"\n")

# Replies to the two cursor queries that start every line.
def smart(cols, *lines, start=1):
    reply = b"\x1b[1;%dR" % start
    wide = b"\x1b[1;%dR" % cols
    return b"".join(reply + wide + line for line in lines)

up, down, right, left = b"\x1b[A", b"\x1b[B", b"\x1b[C", b"\x1b[D"
home, end, delete = b"\x1b[H", b"\x1b[F", b"\x1b[3~"
sessions = [
    smart(100, b"version\r"), smart(80, b"version\r"), smart(20, b"version\r"), smart(100, b"version\r", start=5),
    smart(100, b"version\r", start=200), b"garbage\r", b"\x1b[1;1R\x1b[xR" + b"version\r", b"\n\x1b[1;1R\n\n\x1b[2;90Rversion\r",
    smart(100, b"help", b""), smart(100, b"help\r"), smart(100, b"help \x7f\r"),
    smart(100, b"ver\t\r"), smart(100, b"co\t\t\t\t\t\r"), smart(100, b"co\t\x1b[Dx\r"), smart(100, b"co\t\t\x1bOHx\r"),
    smart(100, b"zz\t\r"), smart(100, b"\t\r"), smart(100, b"re\t clear\r"), smart(100, b"co\t"),
    smart(100, b"one\r", b"two\r", b"two\r", b"\r", up + up + b"\r", up + up + up + down + b"x\r"),
    smart(100, b"one\r", up + up + up + down + down + down + b"\r"), smart(100, b"abc" + up + down + b"\r"),
    smart(100, b"one\r", b"edit" + up + b"!" + down + b"\r", b"\x10\x10\x0e\r"),
    smart(100, b"version x" + left + left + b"yy" + right + b"z\r"), smart(100, b"abc" + home + b"1" + end + b"2" + home + delete + b"\r"),
    smart(100, b"abc\x02\x02\x06\x01\x05\x14\x02\x14\x02\x02\x02\x14\r"), smart(100, b"one two  three\x17\x17x\x15\x0bab\x02\x0b\r"),
    smart(100, b"one two" + left * 2 + b"\x17\r"), smart(100, b"abc\x0c\r"), smart(100, b"abc\x03", b"next\r"),
    smart(100, b"\x04", b"x\x04\x01\x04\r"), smart(100, b"a\x1b", b""), smart(100, b"a\x1b[", b""), smart(100, b"a\x1b[3", b""),
    smart(100, b"a\x1bO", b""), smart(100, b"a\x1bOF\x1bOH\x1bx\x1b[Zb\x1b[5~\x1b[3xc\r"), smart(100, b"\x08\x7f\x1b[Da\x08\x7f\r"),
    smart(80, b"x" * 170 + b"\r"), smart(80, b"x" * 68 + b"y\x7f\x7f\r"), smart(80, b"y" * 200 + home + b"1" + end + b"\x15\r"),
    smart(80, b"help " + b"z" * 70 + left * 3 + b"\r"), smart(100, "version \u00e9\r".encode()), smart(100, b"a\x00\x1f\x07b\r"),
    smart(100, *[b"n%d\r" % i for i in range(40)], up * 40 + b"\r"),
]
for data in sessions:
    for delay in (40, 0):
        emit(f"s {delay}", data)
random.seed(1)
keys = [b"a", b"b", b" ", b"version", b"help", b"\t", up, down, left, right, home, end, delete, b"\x7f", b"\x17", b"\x14", b"\x0b",
        b"\x15", b"\x01", b"\x05", b"x" * 30, b"\x0c"]
for i in range(60):
    lines = [b"".join(random.choice(keys) for _ in range(random.randrange(12))) + b"\r" for _ in range(5)]
    emit("s 40", smart(random.choice([80, 90, 132]), *lines))

for text in ["", " ", "a", " a  b ", "\"a b\"", "a\"b c", "\"a\"b", "\\\"a\\ b\\\\", "a\\nb", "\\", "a\\", "\"a", "\"", "\"\"", "\"\" \"\"", "\"a\\\"b\"",
             " ".join(map(str, range(40))), "a\tb", "a\"\"b", "\\x y", "\"\\x\""]:
    emit("a", text)
for i in range(300):
    emit("a", "".join(random.choice(['a', 'b', ' ', '"', '\\', '\u00e9']) for _ in range(random.randrange(1, 20))))
