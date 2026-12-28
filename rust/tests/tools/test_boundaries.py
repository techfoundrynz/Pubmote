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

    def test_driver_cannot_reach_application_settings(self):
        self.append("app/src/modules/espnow.rs", "use crate::remote::settings;")
        self.assertNewError("uses application")

    def test_module_cannot_use_undeclared_component(self):
        # C++: a public header cannot leak a private dependency, and the include must be declared.
        self.append("app/src/modules/protocol.rs", "fn f() { crate::modules::log_ring::x(); }")
        self.assertNewError("undeclared dependency on support")

    def test_super_paths_and_groups_do_not_hide_a_dependency(self):
        self.append("app/src/modules/protocol.rs", "use super::{json::{self, x}, input_types::*};")
        self.assertNewError("undeclared dependency on json")

    def test_crate_cannot_use_undeclared_crate(self):
        # C++: a component cannot include the implementation of another one.
        manifest = self.root / "crates/hal/Cargo.toml"
        manifest.write_text(manifest.read_text(encoding="utf-8").replace(
            "[dependencies]", "[dependencies]\npm-app.workspace = true", 1), encoding="utf-8")
        self.assertNewError("undeclared dependency on pm-app")

    def test_file_without_mod_line_is_rejected_in_a_module(self):
        (self.root / "crates/hal/src/host/accidental.rs").write_text("fn accidental() {}", encoding="utf-8")
        self.assertNewError("accidental.rs: file is not part of the crate")

    def test_file_without_mod_line_is_rejected_in_the_application(self):
        (self.root / "crates/app/src/remote/accidental.rs").write_text("fn accidental() {}", encoding="utf-8")
        self.assertNewError("accidental.rs: file is not part of the crate")

    def test_dependency_cycle_is_rejected(self):
        original = check_boundaries.REQUIRES["support"]
        self.addCleanup(check_boundaries.REQUIRES.__setitem__, "support", original)
        check_boundaries.REQUIRES["support"] = original | {"transport"}
        self.assertNewError("component cycle")

    def test_connection_state_cannot_become_public(self):
        self.append("app/src/remote/connection.rs", "pub static STATE: Mutex<ConnectionState> = todo!();")
        self.assertNewError("state must remain private")

    def test_settings_state_cannot_become_public(self):
        self.append("app/src/remote/settings.rs", "pub(crate) static S: Critical<DeviceSettings> = todo!();")
        self.assertNewError("state must remain private")

    def test_telemetry_state_cannot_become_public(self):
        self.append("app/src/modules/stats.rs", "pub static REMOTE_STATS: Mutex<RemoteStats> = todo!();")
        self.assertNewError("state must remain private")

    def test_pairing_cannot_reach_slint(self):
        self.append("app/src/remote/pairing.rs", "use slint::ComponentHandle;")
        self.assertNewError("Slint access belongs to UI adapters")

    def test_worker_cannot_use_generated_slint(self):
        self.append("app/src/remote/pairing.rs", "fn f() -> pm_ui::AppWindow { todo!() }")
        self.assertNewError("Slint access belongs to UI adapters")

    def test_worker_cannot_reach_screen_implementation(self):
        self.append("app/src/remote/receiver.rs", "use crate::{screens::pairing_screen};")
        self.assertNewError("workers must use UI adapters")

    def test_panel_cannot_reach_presentation(self):
        path = self.root / "crates/app/src/display/panel.rs"
        if not path.exists():
            path.write_text("", encoding="utf-8")
        self.append("app/src/display/panel.rs", "use crate::ui::navigation;")
        self.assertNewError("panel hardware cannot depend on presentation")

    def test_renderer_cannot_own_screen_lifecycle(self):
        self.append("app/src/display/event_loop.rs", "use crate::screens::menu_screen;")
        self.assertNewError("renderer must delegate")

    def test_application_cannot_touch_the_chip(self):
        # New rule: only pm-hal has an esp and a host version, so chip code elsewhere breaks the tests.
        self.append("app/src/remote/led.rs", "fn f() { esp_hal::system::software_reset(); }")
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
                path = self.root / "crates/app/src/remote/led.rs"
                original = path.read_text(encoding="utf-8")
                self.append("app/src/remote/led.rs", line)
                self.assertNewError("remote/led.rs: threads belong to pm_hal::exec")
                path.write_text(original, encoding="utf-8")
        exec_file = self.root / "crates/hal/src/host/exec.rs"
        exec_file.write_text("pub fn f() { std::thread::spawn(|| {}); }", encoding="utf-8")
        self.assertFalse(any("exec.rs: threads" in e for e in check(self.root)))

    def test_only_one_file_starts_tasks(self):
        self.append("app/src/remote/led.rs", "#[embassy_executor::task]\nasync fn led() {}")
        self.append("app/src/remote/imu.rs", "use pm_hal::exec::{self, Exec}; fn f() { exec::spawn(Exec::Ui, g()); }")
        self.assertNewError("remote/led.rs: tasks are started in")
        self.assertNewError("remote/imu.rs: tasks are started in")
        (self.root / "crates/app/src/tasks.rs").write_text("#[embassy_executor::task]\nasync fn led() {}", encoding="utf-8")
        self.assertFalse(any("tasks.rs: tasks" in e for e in check(self.root)))

    def test_control_path_cannot_use_embassy_timers(self):
        for file, line in (("transmitter", "async fn f() { embassy_time::Timer::after_millis(1).await; }"),
                           ("receiver", "use embassy_time::{Duration, Ticker};"),
                           ("connection", "use embassy_time::*;")):
            self.append(f"app/src/remote/{file}.rs", line)
            self.assertNewError(f"remote/{file}.rs: the control path waits with pm_hal::time")
        self.append("app/src/remote/led.rs", "use embassy_time::Timer;")
        self.assertFalse(any("led.rs: the control path" in e for e in check(self.root)))
        control = self.root / "crates/control/src/link.rs"
        control.parent.mkdir(parents=True)
        control.write_text("use embassy_time::Timer;", encoding="utf-8")
        self.assertNewError("control/src/link.rs: the control path waits")

    def test_stick_loop_cannot_use_embassy_timers(self):
        path = self.root / "crates/app/src/remote/remoteinputs.rs"
        source = path.read_text(encoding="utf-8")
        self.assertIn("time::delay_ticks(", source)
        path.write_text(source.replace("time::delay_ticks(", "Timer::after_ticks(", 1), encoding="utf-8")
        self.assertNewError("the stick waits with pm_hal::time")
        path.write_text(source.replace("async fn sample_stick", "async fn sample", 1), encoding="utf-8")
        self.assertNewError("cannot find sample_stick")

    def test_atomics_cannot_be_on_the_heap(self):
        led = self.root / "crates/app/src/remote/led.rs"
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
                self.append("app/src/remote/led.rs", line)
                self.assertNewError(f"remote/led.rs: {error}")
                led.write_text(original, encoding="utf-8")
        for file, line in (
            ("app/src/remote/led.rs", "static A: AtomicBool = AtomicBool::new(true); type T = Box<&'static AtomicBool>;"),
            ("app/src/remote/led.rs", "struct S { on: bool } fn f(s: S) { Box::new(s); }"),
            ("app/src/remote/led.rs", "#[cfg(test)] mod tests { use alloc::sync::Arc; }"),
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
