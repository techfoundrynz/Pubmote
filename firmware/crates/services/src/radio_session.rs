//! Hands the radio from the board link to Wi-Fi and back, one request at a time.
use crate::{charge::charge_time::charge_time_set_persistence_enabled, restart::pairing_protocol};
use alloc::boxed::Box;
use core::{ffi::CStr, pin::Pin};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel};
use pm_control::comms::*;
use pm_control::{
    boards::{replace_paired_devices, settings_get_active_comms_mode},
    connection::*,
    receiver::*,
    transmitter::*,
};
use pm_hal::{EspErr, EspResult, exec, loge, logi, time::delay_ticks, wifi_core};
use pm_net::wifi::*;
use pm_settings::records::settings_flush;
use pm_settings::{
    state::{settings_get_pairing, settings_set_channel},
    store::reset_all_settings,
    types::PairedDevice,
};

/// Gets the result on the radio session task, so it must not wait.
pub type SessionDone = Box<dyn FnOnce(EspResult) + Send>;
/// Anything that must not run during a hand-over of the radio. Parts that block
/// belong on `exec::on_worker`.
pub type SessionWork = Pin<Box<dyn Future<Output = EspResult> + Send>>;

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
static REQUESTS: Channel<CriticalSectionRawMutex, Request, 4> = Channel::new();

async fn stop_workers() -> EspResult {
    connection_deinit().await?;
    transmitter_deinit().await?;
    receiver_deinit().await
}
fn start_workers() -> EspResult {
    receiver_start()?;
    transmitter_start()?;
    connection_start()
}

struct Session {
    /// Wi-Fi has the radio, or a hand-over failed half-way.
    owned: bool,
    prepared: bool,
    reconnect: bool,
    auto_reconnect: bool,
    transport: CommsType,
}
impl Session {
    const fn new() -> Self {
        Session { owned: false, prepared: false, reconnect: false, auto_reconnect: false, transport: CommsType::Espnow }
    }
    async fn begin(&mut self) -> EspResult {
        if self.owned {
            return Err(EspErr::INVALID_STATE);
        }
        self.transport = comms_get_active_type();
        self.auto_reconnect = connection_get_auto_reconnect();
        self.reconnect = self.auto_reconnect && connection_get_state() != ConnectionState::Disconnected;
        self.owned = true;
        stop_workers().await?;
        connection_set_auto_reconnect(false);
        connection_update_state(ConnectionState::Disconnected);
        self.prepared = true;
        comms_prepare_wifi().await?;
        delay_ticks(20).await;
        wifi_init().await
    }
    async fn end(&mut self) -> EspResult {
        if !self.owned {
            return Ok(());
        }
        stop_workers().await?;
        connection_set_auto_reconnect(false);
        connection_update_state(ConnectionState::Disconnected);
        if self.prepared {
            wifi_set_auto_reconnect(false);
            if wifi_is_initialized() {
                wifi_uninit().await?;
            }
            // A failed hand-over can leave the Wi-Fi driver of ESP-NOW or the BLE host
            // behind.
            if comms_is_initialized() {
                comms_deinit().await?;
            }
            exec::on_worker(stop_wifi_driver).await?;
        }
        delay_ticks(20).await;
        if comms_get_active_type() != self.transport {
            comms_select_driver(self.transport).await?;
        }
        comms_init().await?;
        start_workers()?;
        connection_set_auto_reconnect(self.auto_reconnect);
        if self.reconnect {
            connection_connect_to_default_peer();
        }
        self.owned = false;
        self.prepared = false;
        Ok(())
    }
}
fn stop_wifi_driver() -> EspResult {
    if !wifi_core::is_init() {
        return Ok(());
    }
    match wifi_core::stop() {
        Err(error) if error != EspErr::WIFI_NOT_STARTED => Err(error),
        _ => wifi_core::deinit(),
    }
}

/// Run it through [`radio_session_run`]. After success the board workers stay
/// stopped, and the caller restarts the remote. After a failure they run again.
pub async fn radio_session_reset_settings() -> EspResult {
    // A running worker could save telemetry or the channel between the erase and
    // the restart.
    let mut result = stop_workers().await;
    if result.is_ok() {
        charge_time_set_persistence_enabled(false);
        // After the erase there is no NVS to write to.
        settings_flush().await;
        result = exec::on_worker(reset_all_settings).await;
        if result.is_err() {
            charge_time_set_persistence_enabled(true);
        }
    }
    if result.is_err() {
        delay_ticks(20).await;
        if let Err(error) = start_workers() {
            loge!(TAG, "Reset recovery failed: {error}");
        }
    }
    result
}

/// Saves new paired boards and reconnects to the default one. Call it on `Worker`. The reconnect goes on after the
/// return, because it waits for the radio.
pub fn settings_replace_pairing(devices: &[PairedDevice], default_index: i8) -> EspResult {
    let (result, must_reconnect) = replace_paired_devices(devices, default_index);
    if must_reconnect && let Err(e) = radio_session_run(Box::pin(reconnect()), Box::new(|_| ())) {
        loge!(c"PUBREMOTE-SETTINGS", "Failed to reconnect: {e}");
    }
    result
}
async fn reconnect() -> EspResult {
    let result = connection_switch_comms_mode(settings_get_active_comms_mode()).await;
    // Also after a failure: it reports the state to the user.
    connection_connect_to_default_peer();
    result
}
/// Starts the board link at boot. The permanent tasks of the link and the `Worker` executor must run.
pub async fn radio_start() {
    comms_bind_channel_config(Some(|| settings_get_pairing().channel), Some(settings_set_channel));
    let pairing = pairing_protocol();
    let _ = comms_select_driver(pairing.unwrap_or_else(settings_get_active_comms_mode)).await; // comms_init reports it
    pm_hal::check(comms_init().await);
    if pairing.is_some() {
        // The active board may need the other protocol.
        pm_hal::check(connection_start());
    } else {
        connection_init();
    }
    receiver_init();
    transmitter_init();
}
/// Permanent, on `System`. Runs the requests one after the other.
pub async fn radio_session_task() {
    let mut session = Session::new();
    loop {
        let Request { job, done } = REQUESTS.receive().await;
        let (name, result) = match job {
            Job::Begin => ("Wi-Fi handoff", session.begin().await),
            Job::End => ("Board restoration", session.end().await),
            Job::Work(work) => {
                let result = work.await;
                if let Err(error) = result {
                    loge!(TAG, "Maintenance failed: {error}");
                }
                done(result);
                continue;
            }
        };
        match result {
            Ok(()) => logi!(TAG, "{name} complete"),
            Err(error) => loge!(TAG, "{name} failed: {error}"),
        }
        done(result);
    }
}
fn submit(job: Job, done: SessionDone) -> EspResult {
    REQUESTS.try_send(Request { job, done }).map_err(|_| EspErr::TIMEOUT)
}
/// Stops the board link and starts Wi-Fi.
pub fn radio_session_begin(done: SessionDone) -> EspResult {
    submit(Job::Begin, done)
}
/// Also recovers a half-failed begin. The caller must finish its own network work
/// first.
pub fn radio_session_end(done: SessionDone) -> EspResult {
    submit(Job::End, done)
}
pub fn radio_session_run(work: SessionWork, done: SessionDone) -> EspResult {
    submit(Job::Work(work), done)
}
