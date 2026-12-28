//! Hands the radio from the board link to Wi-Fi and back, on one worker task.
use super::{connection::*, receiver::*, transmitter::*, wifi::*};
use crate::{
    charge::charge_time::charge_time_set_persistence_enabled,
    modules::{comms::*, settings_store::reset_all_settings},
};
use alloc::boxed::Box;
use core::ffi::CStr;
use pm_hal::{
    EspErr, EspResult, FOREVER, loge, logi,
    sync::{Mutex, Queue},
    task::{self, TaskConfig},
    wifi_core,
};

pub type SessionDone = Box<dyn FnOnce(EspResult) + Send>;
pub type SessionWork = Box<dyn FnOnce() -> EspResult + Send>;

const TAG: &CStr = c"PUBREMOTE-RADIO_SESSION";

enum Job {
    Begin,
    End,
    Work(SessionWork),
}
struct Request {
    job: Job,
    done: SessionDone,
}
static REQUESTS: Mutex<Option<&'static Queue<Request>>> = Mutex::new(None);

/// The steps of a session, replaced in the tests.
#[doc(hidden)]
pub trait Steps {
    fn connection_deinit(&mut self) -> EspResult {
        connection_deinit()
    }
    fn transmitter_deinit(&mut self) -> EspResult {
        transmitter_deinit()
    }
    fn receiver_deinit(&mut self) -> EspResult {
        receiver_deinit()
    }
    fn receiver_start(&mut self) -> EspResult {
        receiver_start()
    }
    fn transmitter_start(&mut self) -> EspResult {
        transmitter_start()
    }
    fn connection_start(&mut self) -> EspResult {
        connection_start()
    }
    fn connection_get_state(&mut self) -> ConnectionState {
        connection_get_state()
    }
    fn connection_update_state(&mut self, state: ConnectionState) {
        connection_update_state(state);
    }
    fn connection_get_auto_reconnect(&mut self) -> bool {
        connection_get_auto_reconnect()
    }
    fn connection_set_auto_reconnect(&mut self, enabled: bool) {
        connection_set_auto_reconnect(enabled);
    }
    fn connection_connect_to_default_peer(&mut self) {
        connection_connect_to_default_peer();
    }
    fn comms_get_active_type(&mut self) -> CommsType {
        comms_get_active_type()
    }
    fn comms_select_driver(&mut self, kind: CommsType) -> EspResult {
        comms_select_driver(kind)
    }
    fn comms_prepare_wifi(&mut self) -> EspResult {
        comms_prepare_wifi()
    }
    fn comms_is_initialized(&mut self) -> bool {
        comms_is_initialized()
    }
    fn comms_init(&mut self) -> EspResult {
        comms_init()
    }
    fn comms_deinit(&mut self) -> EspResult {
        comms_deinit()
    }
    fn wifi_init(&mut self) -> EspResult {
        wifi_init()
    }
    fn wifi_uninit(&mut self) -> EspResult {
        wifi_uninit()
    }
    fn wifi_is_initialized(&mut self) -> bool {
        wifi_is_initialized()
    }
    fn wifi_set_auto_reconnect(&mut self, enabled: bool) {
        wifi_set_auto_reconnect(enabled);
    }
    fn wifi_core_is_init(&mut self) -> bool {
        wifi_core::is_init()
    }
    fn wifi_core_stop(&mut self) -> EspResult {
        wifi_core::stop()
    }
    fn wifi_core_deinit(&mut self) -> EspResult {
        wifi_core::deinit()
    }
}
struct Real;
impl Steps for Real {}

fn stop_workers(steps: &mut impl Steps) -> EspResult {
    steps.connection_deinit()?;
    steps.transmitter_deinit()?;
    steps.receiver_deinit()
}
fn start_workers(steps: &mut impl Steps) -> EspResult {
    steps.receiver_start()?;
    steps.transmitter_start()?;
    steps.connection_start()
}

/// The state of a hand-over. Public for the tests.
#[doc(hidden)]
pub struct Session {
    /// Wi-Fi has the radio, or a hand-over failed half-way.
    pub owned: bool,
    prepared: bool,
    reconnect: bool,
    auto_reconnect: bool,
    transport: CommsType,
}
impl Session {
    #[allow(clippy::new_without_default)]
    pub const fn new() -> Self {
        Session { owned: false, prepared: false, reconnect: false, auto_reconnect: false, transport: CommsType::Espnow }
    }
    pub fn begin(&mut self, steps: &mut impl Steps) -> EspResult {
        if self.owned {
            return Err(EspErr::INVALID_STATE);
        }
        self.transport = steps.comms_get_active_type();
        self.auto_reconnect = steps.connection_get_auto_reconnect();
        self.reconnect = self.auto_reconnect && steps.connection_get_state() != ConnectionState::Disconnected;
        self.owned = true;
        stop_workers(steps)?;
        steps.connection_set_auto_reconnect(false);
        steps.connection_update_state(ConnectionState::Disconnected);
        self.prepared = true;
        steps.comms_prepare_wifi()?;
        task::delay_ms(20);
        steps.wifi_init()
    }
    pub fn end(&mut self, steps: &mut impl Steps) -> EspResult {
        if !self.owned {
            return Ok(());
        }
        stop_workers(steps)?;
        steps.connection_set_auto_reconnect(false);
        steps.connection_update_state(ConnectionState::Disconnected);
        if self.prepared {
            steps.wifi_set_auto_reconnect(false);
            if steps.wifi_is_initialized() {
                steps.wifi_uninit()?;
            }
            // A failed hand-over can leave the Wi-Fi driver of ESP-NOW or the BLE
            // host behind.
            if steps.comms_is_initialized() {
                steps.comms_deinit()?;
            }
            if steps.wifi_core_is_init() {
                match steps.wifi_core_stop() {
                    Err(error) if error != EspErr::WIFI_NOT_STARTED => return Err(error),
                    _ => steps.wifi_core_deinit()?,
                }
            }
        }
        task::delay_ms(20);
        if steps.comms_get_active_type() != self.transport {
            steps.comms_select_driver(self.transport)?;
        }
        steps.comms_init()?;
        start_workers(steps)?;
        steps.connection_set_auto_reconnect(self.auto_reconnect);
        if self.reconnect {
            steps.connection_connect_to_default_peer();
        }
        self.owned = false;
        self.prepared = false;
        Ok(())
    }
}

/// Run it through [`radio_session_run`]. After success the board workers stay
/// stopped, and the caller restarts the remote. After a failure they run again.
pub fn radio_session_reset_settings() -> EspResult {
    // A running worker could save telemetry or the channel between the erase and
    // the restart.
    let result = stop_workers(&mut Real).and_then(|()| {
        charge_time_set_persistence_enabled(false);
        reset_all_settings().inspect_err(|_| charge_time_set_persistence_enabled(true))
    });
    if result.is_err() {
        task::delay_ms(20);
        if let Err(error) = start_workers(&mut Real) {
            loge!(TAG, "Reset recovery failed: {}", error.name());
        }
    }
    result
}

fn worker(requests: &Queue<Request>) {
    let mut session = Session::new();
    loop {
        let Some(Request { job, done }) = requests.receive(FOREVER) else { continue };
        let (name, result) = match job {
            Job::Begin => ("Wi-Fi handoff", session.begin(&mut Real)),
            Job::End => ("Board restoration", session.end(&mut Real)),
            Job::Work(work) => ("Maintenance", work()),
        };
        match result {
            Err(error) => loge!(TAG, "{name} failed: {}", error.name()),
            Ok(()) if name != "Maintenance" => logi!(TAG, "{name} complete"),
            Ok(()) => {}
        }
        done(result);
    }
}
/// Reserves the internal worker stack before the board transport starts.
pub fn radio_session_init() -> EspResult {
    let mut requests = REQUESTS.lock();
    if requests.is_some() {
        return Ok(());
    }
    let queue: &'static _ = Box::leak(Box::new(Queue::new(4).ok_or(EspErr::NO_MEM)?));
    // Flash writes need an internal stack. Core 0: the radio driver installs its
    // interrupts on the core that starts it.
    let config = TaskConfig { name: c"radio-session", stack: 4096, priority: 4, core: Some(0) };
    task::spawn(config, move || worker(queue)).map_err(|_| EspErr::NO_MEM)?;
    *requests = Some(queue);
    Ok(())
}
fn submit(job: Job, done: Option<SessionDone>) -> EspResult {
    let queue = *REQUESTS.lock();
    let (Some(queue), Some(done)) = (queue, done) else { return Err(EspErr::INVALID_STATE) };
    queue.send(Request { job, done }, 0).map_err(|_| EspErr::TIMEOUT)
}
/// `done` runs on the radio worker. `end` also recovers a half-failed begin; the
/// caller must finish its own network worker first.
pub fn radio_session_begin(done: Option<SessionDone>) -> EspResult {
    submit(Job::Begin, done)
}
pub fn radio_session_end(done: Option<SessionDone>) -> EspResult {
    submit(Job::End, done)
}
/// Serializes maintenance work on one internal stack (safe for flash writes).
pub fn radio_session_run(work: SessionWork, done: Option<SessionDone>) -> EspResult {
    submit(Job::Work(work), done)
}
