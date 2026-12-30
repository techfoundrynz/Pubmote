#!/usr/bin/env python3
"""Builds the firmware, writes it to a remote and shows the log, or runs the simulator. The extension in `.vscode/extensions` calls this.

    python firmware/tools/remote.py flash monitor

`docs/development.md` explains the commands. `build/remote` holds the chosen board and the known remotes.
"""
import argparse
import codecs
import hashlib
import importlib
import io
import json
import os
from pathlib import Path
import queue
import re
import shlex
import subprocess
import sys
import tarfile
import threading
import time
import urllib.request
import zipfile

if sys.version_info < (3, 11):
    sys.exit("Python 3.11 or later is needed")
sys.path.insert(0, str(Path(__file__).resolve().parent))
import build  # noqa: E402
from boards import BOARDS, VERSION  # noqa: E402

STATE = build.ROOT / "build/remote"
SETTINGS, OWNER, PACKAGES = STATE / "settings.json", STATE / "port-owner", STATE / "python"
ESPRESSIF = 0x303A
XTENSA = "cargo install espup --version 0.19.0 --locked\n" \
         "espup install --targets esp32s3 --toolchain-version 1.100.0.0"
# Name, version if the command shows it, command, how to install it. The same as in docs/development.md.
# Into a folder of its own, because the Python of Linux and Homebrew refuses packages.
ESPTOOL = ("esptool", "5.7.0", [sys.executable, "-m", "esptool", "version"],
           "python -m pip install --upgrade --target build/remote/python esptool==5.7.0")
MKLITTLEFS_TOOL = ("mklittlefs", "", ["mklittlefs", "--version"],
                   "https://github.com/earlephilhower/mklittlefs/releases/tag/3.2.0")
TOOLS = [
    ("Rust", "", ["rustup", "--version"], "https://rustup.rs"),
    ("Rust for Xtensa", "1.100.0", [*shlex.split(os.environ.get("PUBMOTE_CARGO", "cargo +esp")), "--version"], XTENSA),
    ("GCC for Xtensa", "", ["xtensa-esp32s3-elf-gcc", "--version"], XTENSA),
    ESPTOOL,
    MKLITTLEFS_TOOL,
]
# What needs a confirmation.
CLEARS = {
    "erase": "This clears settings, pairings, Wi-Fi, high scores and your own games.",
    "fs": "This replaces all games on the remote, also your own. Settings, pairings and high scores stay.",
}
MKLITTLEFS = STATE / ("mklittlefs.exe" if os.name == "nt" else "mklittlefs")
# The file of the release and its SHA-256.
MKLITTLEFS_FILES = {
    "win32": ("x86_64-w64-mingw32-mklittlefs-975bd0f.zip", "96ffa9a3d561fe80b4575ef4b10b5722480dd87bdaeae8014e9103dcf0697127"),
    "darwin": ("x86_64-apple-darwin15-mklittlefs-975bd0f.tar.gz", "e578482d2da21bcc89db57f700f9e222ba2c9cbe5d7d2f9b9976801a20eab882"),
    "linux": ("x86_64-linux-gnu-mklittlefs-975bd0f.tar.gz", "e4a0948bf5c06cb8fdc216bb81ae89e65bd3d49a6007ddcd4fe4b51fe05abb75"),
}


def use_tools(script):
    """Puts the GCC into PATH, as the script of espup does for a shell. Finds what `install_tools` puts into `STATE`."""
    if str(PACKAGES) not in sys.path:
        sys.path.insert(0, str(PACKAGES))
        os.environ["PYTHONPATH"] = os.pathsep.join(filter(None, [str(PACKAGES), os.environ.get("PYTHONPATH")]))
    if MKLITTLEFS.exists():
        os.environ.setdefault("MKLITTLEFS", str(MKLITTLEFS))
    if script.exists():
        for folder in re.findall(r'(?:Env:|export )PATH ?= ?"([^"]+)[;:]', script.read_text(encoding="utf-8")):
            os.environ["PATH"] = folder + os.pathsep + os.environ["PATH"]


def tool_problems(tools):
    """The tools that are missing or have another version, as (name, problem, how to install it, missing)."""
    for name, version, command, install in tools:
        if name == "mklittlefs":
            command = [os.environ.get("MKLITTLEFS", name), *command[1:]]
        try:
            done = subprocess.run(command, capture_output=True, text=True)
            # On macOS mklittlefs prints its version and then crashes. It works otherwise.
            found = done.returncode == 0 or done.stdout.startswith("mklittlefs ver")
        except OSError:
            found = False
        if not found:
            yield name, f"{name} is missing", install, True
        elif version not in done.stdout:
            yield name, f"{name} has another version than {version}", install, False


def check_tools(tools):
    problems = list(tool_problems(tools))
    for _, problem, _, _ in problems:
        print(problem)
    if any(missing for *_, missing in problems):
        sys.exit("To install them: python firmware/tools/remote.py tools")


def install_mklittlefs():
    file, digest = MKLITTLEFS_FILES[sys.platform]
    url = f"https://github.com/earlephilhower/mklittlefs/releases/download/3.2.0/{file}"
    with urllib.request.urlopen(url) as reply:
        data = reply.read()
    if hashlib.sha256(data).hexdigest() != digest:
        sys.exit(f"{url} is not the expected file.")
    inside = f"mklittlefs/{MKLITTLEFS.name}"
    if file.endswith(".zip"):
        program = zipfile.ZipFile(io.BytesIO(data)).read(inside)
    else:
        program = tarfile.open(fileobj=io.BytesIO(data)).extractfile(inside).read()
    STATE.mkdir(parents=True, exist_ok=True)
    MKLITTLEFS.write_bytes(program)
    MKLITTLEFS.chmod(0o755)


def download(name):
    """Whether this script gets the tool itself."""
    return name == "mklittlefs" and sys.platform in MKLITTLEFS_FILES


def install_tools(espup_script, yes=False):
    """Asks for each tool that is missing or has another version, and installs it."""
    done = set()
    for name, problem, install, _ in tool_problems(TOOLS):
        if install in done:
            continue
        done.add(install)
        print(f"\n{problem}. To install it:\n{install}")
        if install.startswith("https:") and not download(name):
            continue
        if not yes and input("Install it now? y or n: ").strip().lower() != "y":
            continue
        if download(name):
            install_mklittlefs()
        else:
            for line in install.splitlines():
                command = shlex.split(line)
                command[0] = sys.executable if command[0] == "python" else command[0]
                if subprocess.run(command, cwd=build.ROOT).returncode:
                    sys.exit("That failed. See docs/development.md.")
        use_tools(espup_script)
    problems = [problem for _, problem, _, _ in tool_problems(TOOLS)]
    print("\n" + ("\n".join(problems) or "All tools are there."))
    if yes and problems:
        sys.exit(1)


def clean():
    """Deletes what Cargo compiled. The images in `firmware/dist` stay: their `.elf` files read core dumps."""
    command = [*shlex.split(os.environ.get("PUBMOTE_CARGO", "cargo +esp")), "clean"]
    if subprocess.run(command, cwd=build.FIRMWARE).returncode:
        sys.exit("That failed.")


def simulator(board):
    """Builds the simulator and runs it until its window closes. Settings and high scores stay for the next time."""
    # It needs no tool of the list above but Rust, and says so itself.
    command = [sys.executable, str(build.ROOT / "firmware/simulator/simulator.py"), "run", "--board", board,
               "--state", str(build.ROOT / "build/simulator/state" / board)]
    if subprocess.run(command, cwd=build.ROOT).returncode:
        sys.exit("The simulator failed.")


def load_settings():
    if SETTINGS.exists():
        return json.loads(SETTINGS.read_text(encoding="utf-8"))
    return {"board": None, "remotes": {}}


def save_settings(settings):
    STATE.mkdir(parents=True, exist_ok=True)
    SETTINGS.write_text(json.dumps(settings, indent=2), encoding="utf-8")


def pick(question, lines):
    """The index of the chosen line, or None."""
    for number, line in enumerate(lines, 1):
        print(f"  {number}  {line}")
    answer = input(question).strip()
    return int(answer) - 1 if answer.isdecimal() and 1 <= int(answer) <= len(lines) else None


def choose_board(settings):
    names, chosen = list(BOARDS), None
    while chosen is None:
        chosen = pick("Number of your board: ", [f"{name}: {BOARDS[name]['description']}" for name in names])
    settings["board"] = names[chosen]
    save_settings(settings)


def find_ports(board):
    """The ports that fit the board."""
    from serial.tools.list_ports import comports
    # The chip itself is the USB device, or a bridge of another maker is.
    native = BOARDS[board]["module"]["console"] == "usb"
    return [port for port in sorted(comports()) if port.vid is not None and (port.vid == ESPRESSIF) == native]


def find_port(settings, device=None):
    """The port of the remote. Takes one by itself only if `flash` wrote the same board to it before."""
    board, remotes = settings["board"], settings["remotes"]
    waiting = False
    while True:
        ports = find_ports(board)
        known = [port for port in ports if (port.device == device if device else remotes.get(port.hwid) == board)]
        if len(known) == 1:
            return known[0]
        if ports and not device:
            print(f"\nWhich one is the remote ({board})? A VESC Express can look the same: if in doubt, unplug it.")
            chosen = pick("Number, or Enter to search again: ", [
                f"{port.device}  {port.description}  {port.hwid}  {remotes.get(port.hwid, '')}" for port in ports])
            if chosen is not None:
                return ports[chosen]
        elif not waiting:
            waiting = True
            print("Waiting for the remote. Connect USB, or hold its power button for a second if it sleeps.")
        time.sleep(0.5)


def claim_port():
    """A monitor that is open sees the new owner and closes the port."""
    owner = str(time.time_ns())
    STATE.mkdir(parents=True, exist_ok=True)
    OWNER.write_text(owner)
    time.sleep(0.5)
    return owner


def build_board(board, *options):
    check_tools(TOOLS)
    command = [sys.executable, str(build.ROOT / "firmware/tools/build.py"), "--variant", "dev", *options, board]
    if subprocess.run(command).returncode:
        sys.exit("The build failed.")


def flash(settings, what="flash", device=None, yes=False):
    """Writes the firmware (`flash`), the games (`fs`) or everything (`erase`). Returns the name of the port."""
    board = settings["board"]
    if what in CLEARS and not yes and input(f"{CLEARS[what]}\nType {what} to go on: ").strip() != what:
        sys.exit("Nothing was changed.")
    at = {name: (offset, size) for name, _, _, offset, size in
          build.partitions(build.PARTITIONS.read_text(encoding="utf-8"))}
    image = f"{build.ROOT / 'firmware/dist' / board}-v{VERSION}.dev"
    STATE.mkdir(parents=True, exist_ok=True)
    if what == "fs":
        check_tools([ESPTOOL, MKLITTLEFS_TOOL])
        filesystem = STATE / "littlefs.bin"
        build.make_filesystem(filesystem)
        parts = [hex(at["littlefs"][0]), str(filesystem)]
    elif what == "erase":
        build_board(board, "--merged")
        parts = ["0", f"{image}.merged.bin"]
    else:
        build_board(board)
        # As `erase-region`, but in the same connection: the port can go away for a moment after each command.
        erased = STATE / "erased.bin"
        erased.write_bytes(b"\xff" * at["otadata"][1])
        parts = [hex(at["otadata"][0]), str(erased), hex(at["app0"][0]), f"{image}.bin"]
    print("\nKeep the vehicle switched off: the remote connects to a paired board by itself.")
    while True:
        port = find_port(settings, device)
        claim_port()
        print(f"Writing {'the games' if what == 'fs' else board} to {port.device}", flush=True)
        command = [sys.executable, "-m", "esptool", "--chip", "esp32s3", "-p", port.device, "write-flash", *parts]
        if subprocess.run(command).returncode == 0:
            if what != "fs":
                settings["remotes"][port.hwid] = board
                save_settings(settings)
            return port.device
        print("\nThat failed. Close other programs that use the port. If the remote sleeps, hold its power button for\n"
              "a second.")
        if device:
            sys.exit(1)
        input("Enter tries again, Ctrl+C ends: ")


def info(settings, tools=False):
    """What the extension shows, as JSON."""
    board = settings["board"] if settings["board"] in BOARDS else None
    try:
        ports = find_ports(board) if board else []
    except ImportError:  # pyserial comes with esptool. `watch` finds it once it is there.
        ports = []
        importlib.invalidate_caches()
    return json.dumps({
        "board": board,
        "boards": {name: BOARDS[name]["description"] for name in BOARDS},
        "ports": [{"device": port.device, "description": port.description,
                   "known": settings["remotes"].get(port.hwid) == board} for port in ports],
        "clears": CLEARS,
        "tools": [{"problem": problem, "missing": missing, "page": None if download(name) or not install.startswith("https:") else install}
                  for name, problem, install, missing in (tool_problems(TOOLS) if tools else [])],
    })


def watch():
    """Prints `info` each time it changes, until stdin closes."""
    threading.Thread(target=lambda: (sys.stdin.read(), os._exit(0)), daemon=True).start()
    last = None
    while True:
        now = info(load_settings())
        if now != last:
            print(now, flush=True)
        last = now
        time.sleep(1)


def monitor(port):
    """Shows the log and sends keys, until Ctrl+C or until another command needs the port."""
    import serial
    from serial.tools.miniterm import Console
    owner = claim_port()
    link = serial.Serial(baudrate=115200, timeout=0.1, write_timeout=1, exclusive=True)
    link.port = port
    # These lines can reset the remote when the port opens.
    link.dtr = False
    link.rts = False
    console, keys = Console(), queue.SimpleQueue()

    def read_keys():
        while True:
            keys.put(console.getkey())

    console.setup()
    threading.Thread(target=read_keys, daemon=True).start()
    decoder = codecs.getincrementaldecoder("utf-8")("replace")
    problem = None
    while OWNER.read_text() == owner:
        text = ""
        while not keys.empty():
            text += keys.get()
        if "\x03" in text:
            break
        try:
            if not link.is_open:
                link.open()
                problem = None
                console.write(f"\r\n--- {port}, Ctrl+C ends ---\r\n")
            if text:
                link.write(text.replace("\n", "\r\n").encode())
            console.write(decoder.decode(link.read(link.in_waiting or 1)))
        except OSError as error:  # Also what pyserial raises. The port goes away when the remote restarts or sleeps.
            link.close()
            if problem != str(error):
                problem = str(error)
                console.write(f"\r\n--- {problem}. Trying again, Ctrl+C ends ---\r\n")
            time.sleep(0.5)
    link.close()
    console.write("\r\n--- Port closed ---\r\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("commands", nargs="+", metavar="command", choices=[
        "board", "tools", "clean", "build", "flash", "fs", "erase", "monitor", "simulator", "info", "watch"],
        help="one or more of %(choices)s, in this order. `flash` and `erase` build first, `fs` writes the games")
    parser.add_argument("--board", choices=BOARDS, metavar="NAME", help="choose this board")
    parser.add_argument("--port", help="use this port. A failed flash then ends instead of asking")
    parser.add_argument("--yes", action="store_true", help="do not ask before `tools`, `fs` and `erase`")
    parser.add_argument("--tools", action="store_true", help="`info` also checks the tools")
    args = parser.parse_args()
    commands = args.commands
    espup_script = Path.home() / ("export-esp.ps1" if os.name == "nt" else "export-esp.sh")
    use_tools(espup_script)
    settings = load_settings()
    if args.board:
        settings["board"] = args.board
        save_settings(settings)
    if "info" in commands:
        return print(info(settings, args.tools))
    if "watch" in commands:
        return watch()
    if "tools" in commands:
        install_tools(espup_script, args.yes)
    if "clean" in commands:
        clean()
    if ("board" in commands and not args.board) or (
            not {"tools", "clean"}.issuperset(commands) and settings["board"] not in BOARDS):
        choose_board(settings)
    port = args.port
    if "build" in commands:
        build_board(settings["board"])
    for what in ("flash", "fs", "erase"):
        if what in commands:
            port = flash(settings, what, port, args.yes)
    if "monitor" in commands:
        check_tools([ESPTOOL])
        monitor(port or find_port(settings).device)
    if "simulator" in commands:
        simulator(settings["board"])


if __name__ == "__main__":
    try:
        main()
    except KeyboardInterrupt:
        print("\nStopped.")
        sys.exit(130)
