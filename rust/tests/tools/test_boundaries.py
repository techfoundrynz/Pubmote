"""The boundary rules of the C++ firmware, for the Rust crates. Old test: tests/test_firmware_boundaries.py."""
from pathlib import Path
import shutil
import tempfile
import unittest

import check_boundaries
from check_boundaries import check, paths

RUST = Path(__file__).resolve().parents[2]


class BoundariesTest(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory(prefix="pubmote-boundaries-")
        self.addCleanup(self.directory.cleanup)
        self.root = Path(self.directory.name)
        for path in (RUST / "crates").rglob("*"):
            if path.suffix == ".rs" or path.name == "Cargo.toml":
                destination = self.root / path.relative_to(RUST)
                destination.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(path, destination)
        # Work in progress elsewhere must not hide what a case adds, nor fail it.
        self.before = check(self.root)

    def append(self, relative, content):
        with (self.root / "crates" / relative).open("a", encoding="utf-8") as output:
            output.write("\n" + content + "\n")

    def assertNewError(self, text):
        new = set(check(self.root)) - set(self.before)
        self.assertTrue(any(text in error for error in new), new)

    def test_current_architecture_passes(self):
        self.assertEqual([e for e in self.before if not check_boundaries.still_to_convert(e)], [])

    def add_dependency(self, crate, line):
        manifest = self.root / f"crates/{crate}/Cargo.toml"
        text = manifest.read_text(encoding="utf-8")
        self.assertIn("[dependencies]\n", text)
        manifest.write_text(text.replace("[dependencies]\n", f"[dependencies]\n{line}\n", 1), encoding="utf-8")

    def test_driver_cannot_reach_application_settings(self):
        for line in ("use pm_settings::state::settings_get_pairing;", "use crate::pairing;", "use super::{comms::x, connection::y};"):
            with self.subTest(line):
                path = self.root / "crates/control/src/espnow.rs"
                original = path.read_text(encoding="utf-8")
                self.append("control/src/espnow.rs", line)
                self.assertNewError("espnow.rs: a link carries bytes and cannot use")
                path.write_text(original, encoding="utf-8")
        self.append("control/src/espnow.rs", "use pm_settings::types::Mac as M; use super::comms::CommsType as T;")
        self.assertEqual(check(self.root), self.before)

    def test_crate_cannot_use_undeclared_crate(self):
        # C++: a component cannot include another one that it does not require, nor anything of the application.
        # Without the dependency Cargo does not find the crate, whatever way the path is written.
        for crate, other in (("hal", "app"), ("control", "screens"), ("control", "services"), ("services", "screens"),
                             ("drivers", "settings"), ("net", "control"), ("core", "hal"), ("ui", "settings")):
            self.add_dependency(crate, f"pm-{other}.workspace = true")
            self.assertNewError(f"pm-{crate}: undeclared dependency on pm-{other}")

    def test_workers_and_drivers_cannot_use_slint(self):
        # C++: pairing, other workers and the panel cannot use Slint, its generated code or a screen.
        for crate in ("control", "services", "drivers", "net"):
            self.add_dependency(crate, 'slint = "1"\npm-ui.workspace = true')
            self.assertNewError(f"pm-{crate}: Slint belongs to")
            self.assertNewError(f"pm-{crate}: undeclared dependency on pm-ui")
        self.append("app/src/boot.rs", "fn f() -> pm_ui::AppWindow { todo!() }")
        self.assertNewError("boot.rs: Slint access belongs to pm-screens")

    def test_file_without_mod_line_is_rejected_in_a_module(self):
        (self.root / "crates/hal/src/host/accidental.rs").write_text("fn accidental() {}", encoding="utf-8")
        self.assertNewError("accidental.rs: file is not part of the crate")

    def test_file_without_mod_line_is_rejected_in_the_application(self):
        (self.root / "crates/app/src/accidental.rs").write_text("fn accidental() {}", encoding="utf-8")
        self.assertNewError("accidental.rs: file is not part of the crate")

    def test_connection_state_cannot_become_public(self):
        self.append("control/src/connection.rs", "pub static STATE: Mutex<ConnectionState> = todo!();")
        self.assertNewError("state must remain private")

    def test_settings_state_cannot_become_public(self):
        self.append("settings/src/records.rs", "pub(crate) static S: Critical<DeviceSettings> = todo!();")
        self.assertNewError("state must remain private")

    def test_telemetry_state_cannot_become_public(self):
        self.append("control/src/stats.rs", "pub static REMOTE_STATS: Mutex<RemoteStats> = todo!();")
        self.assertNewError("state must remain private")

    def test_renderer_cannot_own_screen_lifecycle(self):
        self.append("screens/src/display/event_loop.rs", "use crate::screens::menu_screen;")
        self.assertNewError("renderer must delegate")

    def test_application_cannot_touch_the_chip(self):
        # New rule: only pm-hal has an esp and a host version, so chip code elsewhere breaks the tests.
        self.append("services/src/led.rs", "fn f() { esp_hal::system::software_reset(); }")
        self.assertNewError("chip crate esp_hal belongs to pm-hal")

    def test_layers_do_not_reach_upward(self):
        # Every crate may use only crates that come before it in the list.
        seen = set()
        for name, allowed in check_boundaries.CRATES.items():
            self.assertLessEqual(allowed, seen, name)
            seen.add(name)

    def test_only_exec_makes_threads(self):
        for line in ("fn f() { std::thread::spawn(|| {}); }", "use pm_hal::{task::{self, spawn}};",
                     "use std::thread::{self, Builder};", "static S: PsramStack = PsramStack::new();"):
            with self.subTest(line):
                path = self.root / "crates/services/src/led.rs"
                original = path.read_text(encoding="utf-8")
                self.append("services/src/led.rs", line)
                self.assertNewError("src/led.rs: threads belong to pm_hal::exec")
                path.write_text(original, encoding="utf-8")
        exec_file = self.root / "crates/hal/src/host/exec.rs"
        exec_file.write_text("pub fn f() { std::thread::spawn(|| {}); }", encoding="utf-8")
        self.assertFalse(any("exec.rs: threads" in e for e in check(self.root)))

    def test_only_one_file_starts_tasks(self):
        self.append("services/src/led.rs", "#[embassy_executor::task]\nasync fn led() {}")
        self.append("services/src/imu.rs", "use pm_hal::exec::{self, Exec}; fn f() { exec::spawn(Exec::Ui, g()); }")
        self.assertNewError("src/led.rs: tasks are started in")
        self.assertNewError("src/imu.rs: tasks are started in")
        (self.root / "crates/app/src/tasks.rs").write_text("#[embassy_executor::task]\nasync fn led() {}", encoding="utf-8")
        self.assertFalse(any("tasks.rs: tasks" in e for e in check(self.root)))

    def test_control_path_cannot_use_embassy_timers(self):
        for file, line in (("transmitter", "async fn f() { embassy_time::Timer::after_millis(1).await; }"),
                           ("receiver", "use embassy_time::{Duration, Ticker};"),
                           ("connection", "use embassy_time::*;")):
            self.append(f"control/src/{file}.rs", line)
            self.assertNewError(f"src/{file}.rs: the control path waits with pm_hal::time")
        self.append("services/src/led.rs", "use embassy_time::Timer;")
        self.assertFalse(any("led.rs: the control path" in e for e in check(self.root)))

    def test_stick_loop_cannot_use_embassy_timers(self):
        path = self.root / "crates/control/src/remoteinputs.rs"
        source = path.read_text(encoding="utf-8")
        self.assertIn("time::delay_ticks(", source)
        path.write_text(source.replace("time::delay_ticks(", "Timer::after_ticks(", 1), encoding="utf-8")
        self.assertNewError("the stick waits with pm_hal::time")
        path.write_text(source.replace("async fn sample_stick", "async fn sample", 1), encoding="utf-8")
        self.assertNewError("cannot find sample_stick")

    def test_atomics_cannot_be_on_the_heap(self):
        led = self.root / "crates/services/src/led.rs"
        original = led.read_text(encoding="utf-8")
        for line, error in (
            ("use alloc::{boxed::Box, sync::{Arc, Weak}};", "alloc::sync uses atomics"),
            ("fn f() { alloc::sync::Arc::new(1); }", "alloc::sync uses atomics"),
            ("use alloc::sync;", "alloc::sync uses atomics"),
            ("use alloc::task::Wake;", "alloc::sync uses atomics"),
            ("use portable_atomic_util::Arc;", "portable_atomic_util uses the same instruction"),
            ("fn f() { Box::new(AtomicBool::new(true)); }", "AtomicBool contains atomics"),
            ("type T = Rc<Signal<CriticalSectionRawMutex, u8>>;", "Signal contains atomics"),
            ("fn f() { let a = vec![AtomicU32::new(0)]; }", "AtomicU32 contains atomics"),
            ("struct Inner { busy: AtomicBool } struct Outer(Inner); fn f() { Box::new(Outer(a)); }", "Outer contains atomics"),
        ):
            with self.subTest(line):
                self.append("services/src/led.rs", line)
                self.assertNewError(f"src/led.rs: {error}")
                led.write_text(original, encoding="utf-8")
        for file, line in (
            ("services/src/led.rs", "static A: AtomicBool = AtomicBool::new(true); type T = Box<&'static AtomicBool>;"),
            ("services/src/led.rs", "struct S { on: bool } fn f(s: S) { Box::new(s); }"),
            ("services/src/led.rs", "#[cfg(test)] mod tests { use alloc::sync::Arc; }"),
            ("hal/src/host/adc.rs", "use alloc::sync::Arc;"),
            ("hal/src/esp/exec.rs", "fn f() { Box::new(Signal::new()); }"),
        ):
            with self.subTest(line):
                self.append(file, line)
                self.assertFalse(any("atomics" in e for e in set(check(self.root)) - set(self.before)))

    def test_core_has_no_clock(self):
        manifest = self.root / "crates/core/Cargo.toml"
        manifest.parent.mkdir(parents=True, exist_ok=True)
        manifest.write_text('[package]\nname = "pm-core"\n[dependencies]\nembassy-time = "0.5"\nslint = "1"\n', encoding="utf-8")
        self.assertNewError("pm-core: pure logic does not wait")
        self.assertNewError("pm-core: Slint belongs to")

    def test_comments_and_strings_are_not_paths(self):
        found = paths('// use crate::screens::a;\nconst A: &str = "crate::ui::b"; /* slint::c */ use crate::x::{y, z as w};', [])
        self.assertEqual(found, {"crate::x::y", "crate::x::z"})


if __name__ == "__main__":
    unittest.main()
