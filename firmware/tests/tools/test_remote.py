"""`remote.py` with a fake build, esptool and serial port."""
import contextlib
import hashlib
import io
import json
import os
from pathlib import Path
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest import mock
import zipfile

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "firmware/tools"))
import remote  # noqa: E402

BOARD, UART_BOARD = "pingumote_esp32s3_touch_amoled_132", "avaspark_esp32s3_touch_128"


def port(device, vid=0x303A):
    return SimpleNamespace(device=device, vid=vid, description="", hwid=f"id of {device}")


class RemoteTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.state = Path(folder.name)
        self.ports, self.answers, self.runs, self.results = [], [], [], []
        list_ports = SimpleNamespace(comports=lambda: self.ports)
        self.output = io.StringIO()
        # `sorted=list`: the ports of pyserial can be compared, the ones here not.
        for patch in (
                mock.patch.multiple(remote, STATE=self.state, SETTINGS=self.state / "settings.json",
                                    OWNER=self.state / "port-owner", MKLITTLEFS=self.state / "mklittlefs.exe",
                                    PACKAGES=self.state / "python", sorted=list, create=True),
                mock.patch.object(sys, "path", list(sys.path)),
                mock.patch.object(remote.time, "sleep"),
                mock.patch.object(remote.subprocess, "run", self.run_command),
                mock.patch("builtins.input", lambda _: self.answers.pop(0)),
                mock.patch.dict(sys.modules, {"serial": SimpleNamespace(), "serial.tools": SimpleNamespace(),
                                              "serial.tools.list_ports": list_ports}),
                mock.patch.dict(os.environ),
                contextlib.redirect_stdout(self.output)):
            patch.__enter__()
            self.addCleanup(patch.__exit__, None, None, None)

    def run_command(self, command, **_):
        if command[-1] in ("--version", "version"):
            return SimpleNamespace(returncode=0, stdout="1.100.0 5.7.0 3.2.0")
        self.runs.append(command)
        return SimpleNamespace(returncode=self.results.pop(0) if self.results else 0)

    def settings(self, board=BOARD, **remotes):
        return {"board": board, "remotes": {f"id of {name}": known for name, known in remotes.items()}}

    def test_flash_keeps_settings(self):
        self.ports, self.answers = [port("COM4")], ["1"]
        self.assertEqual(remote.flash(self.settings()), "COM4")
        built, written = self.runs
        self.assertEqual(built[2:], ["--variant", "dev", BOARD])
        self.assertEqual(written[1:8], ["-m", "esptool", "--chip", "esp32s3", "-p", "COM4", "write-flash"])
        self.assertEqual((written[8], written[10]), ("0xe000", "0x10000"))
        self.assertEqual(Path(written[9]).read_bytes(), b"\xff" * 0x2000)
        self.assertEqual(Path(written[11]), ROOT / f"firmware/dist/{BOARD}-v{remote.VERSION}.dev.bin")
        self.assertEqual(len(written), 12)

    def test_asks_only_for_a_new_remote(self):
        self.ports, self.answers = [port("COM4"), port("COM5")], ["2"]
        remote.flash(self.settings())
        self.assertEqual(remote.find_port(remote.load_settings()).device, "COM5")
        # It was another board before, or two known ones are there: ask.
        for settings in (self.settings(COM5=UART_BOARD), self.settings(COM4=BOARD, COM5=BOARD)):
            self.answers = ["", "1"]
            self.assertEqual(remote.find_port(settings).device, "COM4")
            self.assertEqual(self.answers, [])

    def test_offers_only_ports_that_fit_the_board(self):
        self.ports = [port("COM1", None), port("COM4"), port("COM7", 0x1A86)]
        for board, device in ((BOARD, "COM4"), (UART_BOARD, "COM7")):
            self.answers = ["1"]
            self.assertEqual(remote.find_port(self.settings(board)).device, device)

    def test_failed_flash_asks_again_and_remembers_nothing(self):
        self.ports, self.answers, self.results = [port("COM4"), port("COM5")], ["1", "", "2"], [0, 2, 0]
        self.assertEqual(remote.flash(self.settings()), "COM5")
        self.assertEqual(remote.load_settings()["remotes"], {"id of COM5": BOARD})

    def test_failed_build_writes_nothing(self):
        self.results = [1]
        with self.assertRaises(SystemExit):
            remote.flash(self.settings())
        self.assertEqual(len(self.runs), 1)

    def test_simulator_needs_only_a_board(self):
        remote.save_settings(self.settings())
        with mock.patch.object(sys, "argv", ["remote.py", "simulator"]), \
                mock.patch.object(remote, "tool_problems", side_effect=AssertionError):
            remote.main()
            self.assertEqual(self.runs, [[
                sys.executable, str(ROOT / "firmware/simulator/simulator.py"), "run", "--board", BOARD,
                "--state", str(ROOT / "build/simulator/state" / BOARD)]])
            self.results = [1]
            self.assertRaises(SystemExit, remote.main)

    def test_erase_needs_a_word(self):
        self.answers = ["y"]
        with self.assertRaises(SystemExit):
            remote.flash(self.settings(), "erase")
        self.assertEqual(self.runs, [])
        self.ports, self.answers = [port("COM4")], ["erase", "1"]
        remote.flash(self.settings(), "erase")
        self.assertIn("--merged", self.runs[0])
        self.assertEqual(self.runs[1][8], "0")
        self.assertTrue(self.runs[1][9].endswith(".dev.merged.bin"))

    def test_games_need_no_build(self):
        self.ports, self.answers = [port("COM4")], ["fs", "1"]
        remote.flash(self.settings(), "fs")
        made, written = self.runs
        self.assertIn("--build-fs", made)
        self.assertIn(str(ROOT / "fs/games/tetris.lua"), made)
        self.assertEqual(written[7:], ["write-flash", "0xdf0000", str(self.state / "littlefs.bin")])
        self.assertFalse(remote.SETTINGS.exists())  # It says nothing about the board.

    def test_with_a_port_it_never_asks(self):
        self.ports = [port("COM4", 0x1A86)]
        remote.time.sleep.side_effect = lambda _: setattr(self, "ports", [port("COM4"), port("COM5")])
        for what in ("flash", "fs", "erase"):
            self.assertEqual(remote.flash(self.settings(), what, "COM5", yes=True), "COM5")
        self.results = [0, 2]
        with self.assertRaises(SystemExit):
            remote.flash(self.settings(), "flash", "COM5")

    def test_info(self):
        self.ports = [port("COM4"), port("COM5"), port("COM7", 0x1A86)]
        shown = json.loads(remote.info(self.settings(COM5=BOARD)))
        self.assertEqual([(p["device"], p["known"]) for p in shown["ports"]], [("COM4", False), ("COM5", True)])
        self.assertEqual((shown["board"], list(shown["boards"]), shown["tools"]), (BOARD, list(remote.BOARDS), []))

    def test_info_without_a_board_or_tools(self):
        with mock.patch.object(remote.subprocess, "run", side_effect=FileNotFoundError):
            shown = json.loads(remote.info(self.settings(None), tools=True))
        self.assertEqual((shown["board"], shown["ports"]), (None, []))
        pages = {tool["problem"].split(" is ")[0]: tool["page"] for tool in shown["tools"]}
        self.assertEqual(pages, {"Rust": "https://rustup.rs", "Rust for Xtensa": None, "GCC for Xtensa": None, "esptool": None,
                                 "mklittlefs": None})

    def test_watch_tells_only_changes(self):
        remote.save_settings(self.settings())
        steps = [[port("COM4")], [port("COM4")], []]

        def sleep(_):
            if not steps:
                raise KeyboardInterrupt
            self.ports = steps.pop(0)

        remote.time.sleep.side_effect = sleep
        with mock.patch.object(remote.threading, "Thread"), self.assertRaises(KeyboardInterrupt):
            remote.watch()
        shown = [[p["device"] for p in json.loads(line)["ports"]] for line in self.output.getvalue().splitlines()]
        self.assertEqual(shown, [[], ["COM4"], []])

    def test_choose_board(self):
        self.answers = ["0", "x", "1"]
        remote.choose_board(self.settings(None))
        self.assertEqual(remote.load_settings()["board"], next(iter(remote.BOARDS)))

    def test_tools(self):
        docs = (ROOT / "docs/development.md").read_text(encoding="utf-8")
        for name, version, _, install in remote.TOOLS:
            self.assertIn(version, docs)
            for line in install.splitlines():
                self.assertIn(line, docs, name)
        with mock.patch.object(remote.subprocess, "run", side_effect=FileNotFoundError), self.assertRaises(SystemExit):
            remote.check_tools([remote.ESPTOOL])
        self.assertIn("esptool is missing", self.output.getvalue())

    def test_mklittlefs_that_crashes_after_its_version(self):
        for printed, missing in (("mklittlefs ver. 0.2.3", 0), ("", 1)):
            crashed = SimpleNamespace(returncode=134, stdout=printed)
            with mock.patch.object(remote.subprocess, "run", return_value=crashed):
                self.assertEqual(len(list(remote.tool_problems([remote.MKLITTLEFS_TOOL]))), missing)

    def test_installs_only_what_the_user_wants(self):
        def run(command, **_):
            if command[-1] in ("--version", "version"):
                return SimpleNamespace(returncode=0, stdout="0.0.0")
            self.runs.append(command)
            return SimpleNamespace(returncode=0)

        with mock.patch.object(remote.subprocess, "run", run):
            self.answers = ["n", "y"]  # Rust for Xtensa, esptool. The others tell no version.
            remote.install_tools(self.state / "none")
        self.assertEqual(self.runs, [[
            sys.executable, "-m", "pip", "install", "--upgrade", "--target", "build/remote/python", "esptool==5.7.0"]])

    def test_installs_mklittlefs(self):
        data = io.BytesIO()
        with zipfile.ZipFile(data, "w") as archive:
            archive.writestr("mklittlefs/mklittlefs.exe", b"program")
        good = hashlib.sha256(data.getvalue()).hexdigest()
        with mock.patch.object(remote.urllib.request, "urlopen", lambda _: io.BytesIO(data.getvalue())):
            for digest in ("other", good):
                with mock.patch.dict(remote.MKLITTLEFS_FILES, {sys.platform: ("x.zip", digest)}):
                    if digest == good:
                        remote.install_mklittlefs()
                    else:
                        self.assertRaises(SystemExit, remote.install_mklittlefs)
                        self.assertFalse(remote.MKLITTLEFS.exists())
        self.assertEqual(remote.MKLITTLEFS.read_bytes(), b"program")
        os.environ.pop("MKLITTLEFS", None)
        remote.use_tools(self.state / "none")
        self.assertEqual(os.environ["MKLITTLEFS"], str(remote.MKLITTLEFS))

    def test_espup_script(self):
        for text, folder in (
                ('$Env:LIBCLANG_PATH = "C:\\x\\libclang.dll"\n$Env:PATH = "C:\\esp\\bin;" + $Env:PATH\n', "C:\\esp\\bin"),
                ('export LIBCLANG_PATH="/x/lib"\nexport PATH="/esp/bin:$PATH"\n', "/esp/bin")):
            os.environ["PATH"] = "old"
            script = self.state / "export-esp"
            script.write_text(text)
            remote.use_tools(script)
            self.assertEqual(os.environ["PATH"], folder + os.pathsep + "old")

    def monitor(self, link, keys):
        """Runs the monitor with a fake port. Returns what it shows."""
        shown = []
        console = SimpleNamespace(setup=lambda: None, write=shown.append, getkey=None)
        serial = SimpleNamespace(Serial=lambda **_: link)
        thread = SimpleNamespace(Thread=lambda **_: SimpleNamespace(start=lambda: None))
        queue = SimpleNamespace(SimpleQueue=lambda: keys)
        with mock.patch.dict(sys.modules, {"serial": serial, "serial.tools.miniterm": SimpleNamespace(Console=lambda: console)}), \
                mock.patch.multiple(remote, threading=thread, queue=queue):
            remote.monitor("COM4")
        return "".join(shown)

    def test_monitor_comes_back_after_a_lost_port(self):
        link = FakeLink([b"one ", OSError("gone"), b"two "])
        shown = self.monitor(link, FakeKeys(["", "help\n", "", "", "\x03"]))
        self.assertRegex(shown, r"(?s)COM4.*one .*gone.*COM4.*two ")
        self.assertEqual(link.written, b"help\r\n")
        self.assertEqual(link.lines_at_open, [(False, False)] * 2)
        self.assertFalse(link.is_open)

    def test_monitor_closes_for_the_next_command(self):
        link = FakeLink([b"one ", remote.claim_port])
        self.monitor(link, FakeKeys([""] * 9))
        self.assertFalse(link.is_open)
        self.assertEqual(link.reads, [])


class FakeKeys:
    """What the user types before each read of the port."""
    def __init__(self, texts):
        self.texts, self.given = texts, False

    def empty(self):
        self.given = not self.given
        return not self.given

    def get(self):
        return self.texts.pop(0)


class FakeLink:
    def __init__(self, reads):
        self.reads, self.written, self.lines_at_open = reads, b"", []
        self.is_open, self.in_waiting, self.dtr, self.rts = False, 0, True, True

    def open(self):
        self.is_open = True
        self.lines_at_open.append((self.dtr, self.rts))

    def close(self):
        self.is_open = False

    def write(self, data):
        self.written += data

    def read(self, _):
        step = self.reads.pop(0) if self.reads else b""
        if isinstance(step, OSError):
            raise step
        if callable(step):
            step()
            return b""
        return step


if __name__ == "__main__":
    unittest.main()
