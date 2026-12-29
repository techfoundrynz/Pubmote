"""The boards in `firmware/boards` and the version in `firmware/VERSION`, for the build tools.

    python firmware/tools/boards.py              the boards of a release as JSON, for the workflows
    python firmware/tools/boards.py --all        every board
    python firmware/tools/boards.py --panels     one board for each panel size
    python firmware/tools/boards.py --version    the firmware version

`crates/board/board_file.rs` checks the content of the files.
"""
import json
from pathlib import Path
import sys
import tomllib

FIRMWARE = Path(__file__).resolve().parents[1]


def load(path):
    """A board file with the entries of its base, as `board_file.rs` reads it."""
    board = tomllib.loads(path.read_text(encoding="utf-8"))
    if "extends" not in board:
        return board
    base = tomllib.loads((path.parent / "base" / f"{board.pop('extends')}.toml").read_text(encoding="utf-8"))
    for name, value in board.items():
        base[name] = {**base.get(name, {}), **value} if isinstance(value, dict) else value
    # `<section> = false` leaves out a section of the base.
    return {name: value for name, value in base.items() if name == "release" or value is not False}


BOARDS = {path.stem: load(path) for path in sorted((FIRMWARE / "boards").glob("*.toml"))}
PANELS = {(board["display"]["width"], board["display"]["height"]): name for name, board in BOARDS.items()}
RELEASE = [name for name, board in BOARDS.items() if board["release"]]
VERSION = (FIRMWARE / "VERSION").read_text(encoding="utf-8").strip()


def bootloader(board):
    module = BOARDS[board]["module"]
    return FIRMWARE / "bootloader" / f"{module['flash']}-{module['console']}.bin"


if __name__ == "__main__":
    lists = {"--all": list(BOARDS), "--panels": list(PANELS.values())}
    print(VERSION if "--version" in sys.argv else json.dumps(lists.get(sys.argv[-1], RELEASE)))
