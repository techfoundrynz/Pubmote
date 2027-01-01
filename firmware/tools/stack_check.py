#!/usr/bin/env python3
"""Checks in a firmware ELF that the deepest calls of every task fit into the stack of its thread.

    python firmware/tools/stack_check.py pubmote.elf
    python firmware/tools/stack_check.py pubmote.elf --path net_driver_task

`build.py` runs it for every image. All async tasks of an executor share one stack. A task is polled by the
executor and never by another task, so the need of an executor is its own frames and the deepest task.

The depth comes from the `entry` instruction of each function and the calls between them. Calls through a pointer
or a `dyn` are not followed. SPARE covers them, with INTERRUPTS for the handlers, which use the stack of the
running thread. The self-test measures the real use on a remote (check `stacks`), and that number counts.

A new task must be added to TASKS. Needs xtensa-esp32s3-elf-objdump, which comes with the linker.
"""
import argparse
from pathlib import Path
import re
import subprocess
import sys

CRATES = Path(__file__).resolve().parents[1] / "crates"
OBJDUMP = "xtensa-esp32s3-elf-objdump"
INTERRUPTS = 1024
# Slint and rustls call much through `dyn`. On a remote, an update used 23 KB more than the calls found here.
SPARE = {"ui": 8192, "update": 32768}
SPARE_OTHERS = 1024
LARGEST_ENTRY = 32760  # The stack watch does not notice a larger frame, which can skip a whole stack.
ROM_CALL = 160  # A function in the ROM, which the ELF does not have.
# Only for callers that give zeno no memory of their own, and Slint always does.
NEVER_CALLED = re.compile(r"zeno::mask::(render|bounds)_without_scratch\b")
TASKS = {
    "system": """init_display_and_imu start_executors start_console console_task sleep_timer_task restart_task
        buttons_task buzzer_task led_task haptic_task imu_task panel_task power_management_task vehicle_monitor_task wifi_task net_driver_task
        net_task update_screen_task wifi_screen_task radio_session_task test_mode_task mem_debug_task selftest_task
        attend""",
    "control": "thumbstick_task stick_navigation_task connection_task receiver_task transmitter_task",
    "worker": "run_queue settings_save_task",
    "ui": "ui_task start_ui",
    "display": "present_task start_frames",
    "bluetooth": "ble_task start_executor",
}
EXECUTOR_OF = {task: executor for executor, tasks in TASKS.items() for task in tasks.split()}

FUNCTION = re.compile(r"^([0-9a-f]{8}) <(.*)>:$")
INSTRUCTION = re.compile(r"^([0-9a-f]{8}):\t(\S+)\t?(.*)$")
CALLS = ("call0", "call4", "call8", "call12")
NOT_WRITTEN = ("s8i", "s16i", "s32", "ssi", "b", "j", "ret", "memw", "isync", "wsr")


class Function:
    def __init__(self, name):
        self.name, self.frame, self.calls, self.unknown = name, 0, set(), 0


SYMBOL = re.compile(r"^([0-9a-f]{8}) .{7} \S+\t([0-9a-f]{8}) ")


def symbol_sizes(lines):
    """Sizes by address, from `objdump -t`. Assembly has none."""
    found = (SYMBOL.match(line) for line in lines)
    return {int(m[1], 16): int(m[2], 16) for m in found if m and int(m[2], 16)}


def parse(lines, sizes={}):
    """Functions by address, from `objdump -d -C --no-show-raw-insn`. objdump also prints the constants behind a
    function as instructions, and some look like calls, so nothing after the end of the symbol counts."""
    functions, current, start, known = {}, None, None, {}
    for line in lines:
        line = line.rstrip()
        if match := FUNCTION.match(line):
            start = int(match[1], 16)
            current, known = functions.setdefault(start, Function(match[2])), {}
            continue
        match = INSTRUCTION.match(line)
        if not match or current is None:
            continue
        address, op, args = int(match[1], 16), match[2], match[3]
        if start in sizes and address >= start + sizes[start]:
            continue
        first = args.split(",")[0].strip()
        if op == "entry":
            if address == start:
                current.frame = int(args.split(",")[1], 0)
        elif op == "sub" and re.fullmatch(r"(a\d+), a1, \1", args) and first in known:
            # `entry` is too small for this frame: l32r a8, size; sub a8, a1, a8; movsp a1, a8
            current.frame += known.pop(first)
        elif op in CALLS or op.startswith("callx"):
            target = known.get(first) if op.startswith("callx") else int(first.split()[0], 16)
            if target is None:
                current.unknown += 1
            else:
                current.calls.add(target)
            # The registers from a8 on belong to the called function.
            known = {register: value for register, value in known.items() if int(register[1:]) < 8}
        elif op == "l32r":
            value = re.search(r"\(([0-9a-f]+)", args)
            known.pop(first, None)
            if value:
                known[first] = int(value[1], 16)
        elif op in ("mov", "mov.n"):
            source = args.split(",")[1].strip()
            known.pop(first, None)
            if source in known:
                known[first] = known[source]
        elif not op.startswith(NOT_WRITTEN):
            known.pop(first, None)
    return functions


class Depths:
    def __init__(self, functions):
        self.functions, self.done = functions, {}

    def of(self, address, callers=frozenset()):
        """Bytes and path of the deepest calls. A recursion counts once."""
        if address in self.done:
            return self.done[address]
        function = self.functions.get(address)
        if function is None:
            return ROM_CALL, (address,)
        deepest, path = 0, ()
        inner = callers | {address}
        for callee in function.calls - inner:
            if callee in self.functions or 0x40000000 <= callee < 0x40060000:
                depth, below = self.of(callee, inner)
                if depth > deepest:
                    deepest, path = depth, below
        self.done[address] = function.frame + deepest, (address, *path)
        return self.done[address]


def stack_sizes(crates=CRATES):
    """The sizes that the source gives to `TaskConfig`, by thread. Each thread gets INTERRUPTS on top."""
    def text(path):
        return (crates / path).read_text(encoding="utf-8")

    def number(pattern, path):
        match = re.search(pattern, text(path))
        if not match:
            raise ValueError(f"{path} has no {pattern}")
        return int(match[1].replace("_", ""))

    sizes = {name.lower(): int(kib) * 1024
             for name, kib in re.findall(r"Exec::(\w+) => (\d+) \* 1024", text("hal/src/lib.rs"))}
    if set(sizes) != set(TASKS):
        raise ValueError(f"stack sizes of {sorted(sizes)}, but tasks of {sorted(TASKS)}")
    sizes["main"] = number(r'c"main", stack: ([\d_]+)', "hal/src/esp/boot.rs")
    sizes["esp_timer"] = number(r'c"esp_timer", stack: ([\d_]+)', "hal/src/esp/timer.rs")
    sizes["update"] = number(r"STACK_BYTES: u32 = (\d+) \* 1024", "net/src/update.rs") * 1024
    if number(r"ISR_STACK: u32 = ([\d_]+)", "hal/src/esp/task.rs") != INTERRUPTS:
        raise ValueError("INTERRUPTS is not ISR_STACK")
    return sizes


def task_name(symbol):
    """`…<a::b::name::{closure#0}>…` → `name`: the first function in it that is not a wrapper."""
    symbol = re.sub(r"pm_hal::(poll_time::measured|esp::exec::spawn_local|esp::exec::start|jobs::\w+)<", "", symbol)
    match = re.search(r"::(\w+)(?:<[^{]*>)?::\{closure#", symbol)
    return match[1] if match else symbol


def roots(functions):
    """What each thread runs: (thread, address, below the executor or not)."""
    found = []
    for address, function in functions.items():
        name = function.name
        if "drop_glue" in name:
            continue
        if re.match(r"<embassy_executor::raw::TaskStorage<.*>>::poll$|<pm_hal::esp::exec::spawn_local<.*call_once", name):
            task = task_name(name)
            if task not in EXECUTOR_OF:
                raise ValueError(f"unknown task {task}: add it to TASKS in firmware/tools/stack_check.py ({name})")
            found.append((EXECUTOR_OF[task], address, True))
        elif re.match(r"<pm_hal::jobs::pack<.*call_once", name):
            thread = "update" if "on_tls_thread" in name else "worker"
            found.append((thread, address, thread == "worker"))
        elif name == "pm_app::boot::app_main":
            found.append(("main", address, False))
        elif re.match(r"<pm_hal::esp::timer::run as .*call_once", name):
            found.append(("esp_timer", address, False))
    return found


def executor_frames(functions):
    """Frames of the executor below each poll, by executor."""
    own = {}
    for function in functions.values():
        if match := re.match(r"<esp_rtos::embassy::Executor>::run(_inner)?::<pm_hal::esp::exec::start<(.*)", function.name):
            task = task_name("::" + match[2].split("::", 1)[1])
            names = ("system", "control", "worker") if task == "start_executors" else (EXECUTOR_OF[task],)
            for name in names:
                own[name] = own.get(name, 0) + function.frame
    return own


def check(functions, sizes):
    """Rows (thread, need, size, path), the need without SPARE."""
    depths, own = Depths(functions), executor_frames(functions)
    queue = max((f.frame for f in functions.values()
                 if re.match(r"<embassy_executor::raw::TaskStorage<pm_hal::jobs::run_queue", f.name)), default=0)
    rows = {}
    for thread, address, polled in roots(functions):
        depth, path = depths.of(address)
        if polled:
            depth += own.get(thread, 0)
            if "jobs::pack" in functions[address].name:
                depth += queue
        if thread not in rows or depth > rows[thread][1]:
            rows[thread] = thread, depth, sizes[thread], path
    for needed in ("system", "control", "worker", "ui", "main", "esp_timer"):
        if needed not in rows:
            raise ValueError(f"no code found for thread {needed}: the names in the ELF have changed")
    return list(rows.values())


def show(functions, path):
    for address in path:
        function = functions.get(address)
        print(f"  {function.frame:6} {function.name[:150]}" if function else f"  {ROM_CALL:6} ROM {address:#x}")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("elf")
    parser.add_argument("--path", metavar="NAME", help="also show the deepest calls of functions with this in the name")
    args = parser.parse_args()
    sys.setrecursionlimit(20000)
    symbols = subprocess.run([OBJDUMP, "-t", args.elf], capture_output=True, text=True, encoding="utf-8", check=True)
    sizes = symbol_sizes(symbols.stdout.splitlines())
    if not sizes:
        raise SystemExit(f"{OBJDUMP} shows no symbol sizes")
    command = [OBJDUMP, "-d", "-C", "--no-show-raw-insn", args.elf]
    with subprocess.Popen(command, stdout=subprocess.PIPE, text=True, encoding="utf-8", errors="replace") as process:
        functions = parse(process.stdout, sizes)
    functions = {address: f for address, f in functions.items() if not NEVER_CALLED.match(f.name)}
    if process.returncode:
        raise SystemExit(f"{OBJDUMP} failed")
    if args.path:
        depths = Depths(functions)
        for address, function in functions.items():
            if args.path in function.name:
                depth, path = depths.of(address)
                print(depth, function.name[:150])
                show(functions, path)
    failed = False
    for function in functions.values():
        if function.frame > LARGEST_ENTRY:
            failed = True
            print(f"TOO LARGE: a frame of {function.frame:,} bytes in {function.name[:150]}")
    print(f"{'thread':10} {'calls':>7} {'spare':>7} {'stack':>7}   deepest")
    for thread, need, size, path in sorted(check(functions, stack_sizes())):
        spare = SPARE.get(thread, SPARE_OTHERS)
        fits = need + spare <= size
        failed |= not fits
        print(f"{thread:10} {need:7,} {size - need:7,} {size:7,}   {functions[path[0]].name[:110]}")
        if not fits:
            print(f"  TOO SMALL: {spare:,} bytes must stay free")
            show(functions, path)
    if failed:
        raise SystemExit("A stack is too small. Make the frames smaller, or the stack larger (firmware/crates/hal/src/lib.rs)")


if __name__ == "__main__":
    main()
