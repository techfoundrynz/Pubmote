"""tools/stack_check.py on a small listing in the form of objdump."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools"))
import stack_check
from stack_check import Depths, check, parse, stack_sizes, task_name

POLL = "<embassy_executor::raw::TaskStorage<{}>>::poll"
RUN = "<esp_rtos::embassy::Executor>::run_inner::<pm_hal::esp::exec::start<pm_app::tasks::{}::{{closure#0}}>::{{closure#0}}::{{closure#0}}, X>"


def function(address, name, frame, *code):
    lines = [f"{address:08x} <{name}>:", f"{address:08x}:\tentry\ta1, {frame}"]
    return lines + [f"{address + 3 * (i + 1):08x}:\t{line}" for i, line in enumerate(code)] + [""]


def firmware(driver_frame=2000, task="pm_net::wifi::net_driver_task::{closure#0}"):
    return parse(sum([
        function(0x42000000, POLL.format(task), 100, "call8\t42000100 <driver>"),
        function(0x42000100, "driver", driver_frame, "l32r\ta8, 42000000 <x> (42000200 <leaf>)", "callx8\ta8"),
        function(0x42000200, "leaf", 32, "callx8\ta8"),
        function(0x42000300, POLL.format("pm_hal::poll_time::measured<pm_control::receiver::receiver_task::{closure#0}>::{closure#0}"), 48),
        function(0x42000400, POLL.format("pm_hal::jobs::run_queue::{closure#0}"), 64),
        function(0x42000500, "<pm_hal::jobs::pack<(), pm_storage::x>::{closure#0} as F>::call_once::{shim:vtable#0}", 500),
        function(0x42000600, POLL.format("pm_screens::display::slint_display::ui_task::{closure#0}"), 900),
        function(0x42000700, "pm_app::boot::app_main", 700, "call8\t42000200 <leaf>"),
        function(0x42000800, "<pm_hal::esp::timer::run as F>::call_once::{shim:vtable#0}", 80),
        function(0x42000900, RUN.format("start_executors"), 80),
        function(0x42000a00, RUN.format("start_ui"), 1000),
    ], []))


class StackCheckTests(unittest.TestCase):
    def rows(self, functions):
        return {thread: (need, size) for thread, need, size, _ in check(functions, stack_sizes())}

    def test_adds_the_deepest_calls_to_the_executor(self):
        rows = self.rows(firmware())
        self.assertEqual(rows["system"][0], 80 + 100 + 2000 + 32)
        self.assertEqual(rows["control"][0], 80 + 48)
        self.assertEqual(rows["worker"][0], 80 + 64 + 500)
        self.assertEqual(rows["ui"][0], 1000 + 900)
        self.assertEqual(rows["main"][0], 700 + 32)
        self.assertEqual(rows["esp_timer"][0], 80)

    def test_a_task_that_is_not_listed_is_an_error(self):
        with self.assertRaisesRegex(ValueError, "unknown task new_task"):
            self.rows(firmware(task="pm_net::new_task::{closure#0}"))

    def test_a_thread_without_code_is_an_error(self):
        functions = {a: f for a, f in firmware().items() if f.name != "pm_app::boot::app_main"}
        with self.assertRaisesRegex(ValueError, "thread main"):
            self.rows(functions)

    def test_follows_only_known_pointers(self):
        functions = parse(
            function(0x42000000, "a", 16, "l32r\ta8, 42000000 <x> (42000100 <b>)", "addi\ta8, a8, 4", "callx8\ta8")
            + function(0x42000100, "b", 64)
            + function(0x42000200, "c", 16, "l32r\ta10, 42000000 <x> (42000100 <b>)", "mov.n\ta8, a10",
                       "s32i\ta8, a1, 0", "callx8\ta8"))
        self.assertEqual((functions[0x42000000].calls, functions[0x42000000].unknown), (set(), 1))
        self.assertEqual(Depths(functions).of(0x42000200)[0], 16 + 64)

    def test_constants_behind_a_function_are_not_calls(self):
        lines = function(0x42000000, "a", 16, "retw.n", "call0\t42000100 <b>") + function(0x42000100, "b", 64)
        table = ["", "SYMBOL TABLE:", "42000000 l     F .text\t00000006 _a", "42000100 g     F .text\t00000000 .hidden b"]
        sizes = stack_check.symbol_sizes(table)
        self.assertEqual(sizes, {0x42000000: 6})
        self.assertEqual(Depths(parse(lines, sizes)).of(0x42000000)[0], 16)
        self.assertEqual(Depths(parse(lines)).of(0x42000000)[0], 16 + 64)

    def test_a_frame_too_large_for_entry(self):
        functions = parse(function(0x42000000, "a", 32, "l32r\ta8, 42000000 <x> (89b0 <y+0x9b0>)", "sub\ta8, a1, a8",
                                   "movsp\ta1, a8", "sub\ta9, a1, a9"))
        self.assertEqual(functions[0x42000000].frame, 32 + 0x89b0)

    def test_a_recursion_counts_once(self):
        functions = parse(function(0x42000000, "a", 16, "call8\t42000100 <b>")
                          + function(0x42000100, "b", 32, "call8\t42000000 <a>", "call8\t40001234 <rom>"))
        self.assertEqual(Depths(functions).of(0x42000000)[0], 16 + 32 + stack_check.ROM_CALL)

    def test_names_of_tasks(self):
        self.assertEqual(task_name("TaskStorage<pm_app::boot::init_display_and_imu::{closure#0}::{closure#0}>"),
                         "init_display_and_imu")
        self.assertEqual(task_name("<pm_hal::esp::exec::spawn_local<pm_hal::poll_time::measured<"
                                   "pm_control::connection::connection_task::{closure#0}>::{closure#0}"), "connection_task")

    def test_the_source_has_a_size_for_every_thread(self):
        self.assertEqual(set(stack_sizes()), set(stack_check.TASKS) | {"main", "esp_timer", "update"})


if __name__ == "__main__":
    unittest.main()
