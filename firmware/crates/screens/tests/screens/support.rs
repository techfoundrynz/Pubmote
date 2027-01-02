//! What every test of a screen needs.
use pm_control::{
    comms::{self, *},
    connection::{self, connection_task},
    input_router::input_router_set_overlay,
    lock,
    receiver::{self, receiver_task},
    remoteinputs, stats,
    transmitter::{self, transmitter_task},
};
use pm_core::input_types::RemoteData;
use pm_hal::{EspResult, exec::block_on, fake, sync::Critical};
use pm_screens::{
    display::{event_loop::fake::Ui, ui_loop::UiLoop},
    screens::stats_screen,
    ui_operation::{TEST_HOOKS, TestHooks},
};
use pm_services::{
    powermanagement,
    radio_session::{SessionDone, SessionWork},
};
use pm_settings::{records::input_pins_load_defaults, state::*, types::*};
use pm_ui::{
    Screen, UiState,
    slint::{Model, ModelRc},
};
use std::{
    collections::VecDeque,
    sync::{
        Mutex,
        atomic::{AtomicU32, Ordering::SeqCst},
    },
};

/// Work that a screen has given to the radio session task, in order.
static WORK: Mutex<VecDeque<(SessionWork, SessionDone)>> = Mutex::new(VecDeque::new());
pub static SLEEP_RESETS: AtomicU32 = AtomicU32::new(0);
/// What went to the radio driver.
static RADIO: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// Makes the driver refuse to disconnect a peer.
pub static DISCONNECT_ERROR: Critical<EspResult> = Critical::new(Ok(()));
pub static DISCOVERY: Critical<Option<DiscoveryCb>> = Critical::new(None);
/// Packets to the board, and the way for its answers.
pub static SENT: Mutex<Vec<Vec<u8>>> = Mutex::new(Vec::new());
pub static RECV: Critical<Option<RecvCb>> = Critical::new(None);
static SEND_DONE: Critical<Option<SendCb>> = Critical::new(None);

fn radio(line: String) {
    RADIO.lock().unwrap().push(line);
}
/// The driver calls since the last question.
pub fn radio_calls() -> Vec<String> {
    core::mem::take(&mut RADIO.lock().unwrap())
}
fn show(mac: &Mac) -> String {
    mac.iter().map(|b| format!("{b:02x}")).collect()
}
struct Recorder;
impl CommsDriver for Recorder {
    fn is_initialized(&self) -> bool {
        true
    }
    fn register_recv_cb(&self, cb: Option<RecvCb>) -> EspResult {
        RECV.set(cb);
        Ok(())
    }
    fn register_send_cb(&self, cb: Option<SendCb>) -> EspResult {
        SEND_DONE.set(cb);
        Ok(())
    }
    fn register_discovery_cb(&self, cb: Option<DiscoveryCb>) -> EspResult {
        DISCOVERY.set(cb);
        radio(if cb.is_some() { "scan" } else { "stop scan" }.into());
        Ok(())
    }
    fn send(&self, peer: &Mac, data: &[u8]) -> EspResult {
        SENT.lock().unwrap().push(data.into());
        if let Some(done) = SEND_DONE.get() {
            done(peer, true);
        }
        Ok(())
    }
    fn connect_peer(&self, peer: &Mac, channel: u8) -> EspResult {
        radio(format!("connect {} {channel}", show(peer)));
        Ok(())
    }
    fn disconnect_peer(&self, peer: &Mac) -> EspResult {
        radio(format!("disconnect {}", show(peer)));
        DISCONNECT_ERROR.get()
    }
    fn peer_exists(&self, _: &Mac) -> bool {
        true
    }
    fn get_peer_channel(&self, _: &Mac) -> u8 {
        0
    }
    fn set_channel(&self, _: u8) -> EspResult {
        Ok(())
    }
}

/// A board of the tests. Bit 7 of the channel marks a BLE board.
pub fn board(last: u8, channel: u8) -> PairedDevice {
    PairedDevice { mac: [0xA0, 1, 2, 0x0B, 0xCD, last], channel, secret_code: 1000 + u32::from(last), vehicle_type: 1 }
}
pub fn pair(settings: &mut SettingsSnapshot, boards: &[PairedDevice], selected: i8) {
    let pairing = &mut settings.pairing;
    pairing.devices[..boards.len()].copy_from_slice(boards);
    pairing.device_count = boards.len() as u8;
    pairing.default_index = selected;
    if let Some(device) = usize::try_from(selected).ok().and_then(|i| boards.get(i)) {
        (pairing.remote_addr, pairing.channel, pairing.secret_code) = (device.mac, device.channel, device.secret_code);
    }
}

/// The running UI with the panel on.
pub struct App {
    pub ui: Ui,
    event_loop: UiLoop,
}
impl App {
    pub fn new() -> App {
        App::with(|_| ())
    }
    /// Starts with these settings, as after a normal boot.
    pub fn with(change: impl FnOnce(&mut SettingsSnapshot)) -> App {
        WORK.lock().unwrap_or_else(|e| e.into_inner()).clear();
        RADIO.lock().unwrap_or_else(|e| e.into_inner()).clear();
        SLEEP_RESETS.store(0, SeqCst);
        DISCONNECT_ERROR.set(Ok(()));
        DISCOVERY.set(None);
        TEST_HOOKS.set(Some(TestHooks {
            radio_session_run: |work, done| {
                WORK.lock().unwrap().push_back((work, done));
                Ok(())
            },
            reset_sleep_timer: || {
                SLEEP_RESETS.fetch_add(1, SeqCst);
            },
        }));

        let mut settings = SettingsSnapshot::ZERO;
        settings.device.bl_level = 200;
        settings.pins = input_pins_load_defaults();
        if settings.pins.btn1_gpio >= 0 {
            fake::gpio::drive(settings.pins.btn1_gpio.into(), settings.pins.btn1_active_level == 0); // Released
        }
        settings.pairing.default_index = -1;
        settings.pairing.secret_code = DEFAULT_PAIRING_SECRET_CODE;
        change(&mut settings);
        settings_state_init(&settings);

        stats::reset();
        stats_screen::reset();
        powermanagement::fake::reset(powermanagement::fake::real_deps());
        comms::fake::reset();
        comms::fake::set_driver(Some(&Recorder));
        connection::fake::reset();
        lock::fake::reset();
        input_router_set_overlay(false);
        receiver::fake::reset();
        transmitter::fake::reset();
        remoteinputs::fake::set_remote_data(RemoteData::default());
        assert_eq!(fake::exec::task_count(), 0, "drop the last App first");
        fake::exec::spawn(connection_task());
        fake::exec::spawn(receiver_task());
        fake::exec::spawn(transmitter_task());
        connection::connection_refresh_pairing_state();

        let panel = pm_drivers::panel::PANEL;
        fake::lcd::attach_panel(pm_board::HOR_RES as usize, pm_board::VER_RES as usize, panel.gap);
        fake::lcd::record(false);
        let ui = Ui::new();
        // The first frame turns the backlight on.
        let mut event_loop = ui.event_loop();
        block_on(event_loop.step());
        ui.start_navigation();
        App { ui, event_loop }
    }
    pub fn state(&self) -> UiState<'_> {
        self.ui.state()
    }
    /// Draws one frame on the panel, as the UI task does.
    pub fn draw(&mut self) {
        block_on(self.event_loop.step());
        fake::exec::run_until_idle(); // A framebuffer has a task that sends it.
    }
    /// Asks for a screen like the UI does. Its setup has run afterwards.
    pub fn open(&self, screen: Screen) {
        self.state().set_screen(screen);
        self.ui.run_pending();
        assert_eq!(self.state().get_screen(), screen);
    }
    #[track_caller]
    pub fn assert_screen(&self, screen: Screen) {
        self.ui.run_pending();
        assert_eq!(self.state().get_screen(), screen);
    }
    /// The overlay is up. The work starts 100 ms after it.
    #[track_caller]
    pub fn assert_busy(&self, message: &str) {
        self.ui.run_pending();
        assert!(self.state().get_processing(), "no operation runs");
        assert_eq!(self.state().get_processing_message(), message);
        assert_eq!(work_count(), 0);
    }
    /// Checks the overlay, runs the operation to its end and gives its result.
    #[track_caller]
    pub fn operate(&self, message: &str) -> EspResult {
        self.assert_busy(message);
        self.ui.advance_ms(100);
        assert_eq!(work_count(), 1);
        let result = run_work();
        self.finish(message);
        result
    }
    /// Runs until the overlay is gone, or until the completion shows the next one.
    fn finish(&self, message: &str) {
        for _ in 0..500 {
            self.ui.advance_ms(1);
            if !self.state().get_processing() || self.state().get_processing_message() != message {
                return;
            }
        }
    }
    /// Same, but the work is lost and gives `result`.
    #[track_caller]
    pub fn operate_with(&self, message: &str, result: EspResult) {
        self.assert_busy(message);
        self.ui.advance_ms(100);
        let (work, done) = take_work();
        drop(work);
        done(result);
        self.finish(message);
    }
    #[track_caller]
    pub fn assert_idle(&self) {
        self.ui.advance_ms(100);
        assert!(!self.state().get_processing() && work_count() == 0, "an operation runs");
    }
    /// The title of the open dialog.
    pub fn dialog(&self) -> Option<String> {
        self.ui.run_pending();
        let state = self.state();
        state.get_show_confirm_dialog().then(|| state.get_confirm_dialog_title().into())
    }
    pub fn accept(&self) {
        self.state().invoke_confirm_dialog_accepted();
        self.ui.run_pending();
    }
    pub fn reject(&self) {
        self.state().invoke_confirm_dialog_rejected();
        self.ui.run_pending();
    }
}
impl Drop for App {
    fn drop(&mut self) {
        if self.state().get_screen() == Screen::Stats {
            stats_screen::teardown_stats_properties();
        }
        fake::exec::reset();
        TEST_HOOKS.set(None);
        comms::fake::reset();
    }
}

pub fn work_count() -> usize {
    WORK.lock().unwrap().len()
}
fn take_work() -> (SessionWork, SessionDone) {
    WORK.lock().unwrap().pop_front().expect("no work was submitted")
}
/// Runs the oldest work as the radio session task does.
pub fn run_work() -> EspResult {
    let (work, done) = take_work();
    let result = block_on(work);
    done(result);
    result
}
pub fn rows<T: 'static>(model: ModelRc<T>) -> Vec<T> {
    (0..model.row_count()).map(|i| model.row_data(i).unwrap()).collect()
}
pub fn logged(text: &str) -> bool {
    fake::log::lines().iter().any(|line| line.contains(text))
}
