//! The Wi-Fi driver itself, `esp_wifi_init` to `esp_wifi_deinit`. ESP-NOW and
//! the station share it: whoever needs it calls `init` unless [`is_init`].
//! Call `init` and `deinit` from a task that is pinned to core 0.
use crate::{EspErr, EspResult, types::WifiCountry};
use alloc::vec::Vec;
use std::sync::Mutex;

/// `esp_wifi_init`. Also starts the station mode, as `esp-radio` does. Fine to
/// call while the driver is up. An error leaves nothing behind.
pub fn init() -> EspResult {
    fake::call(fake::Call::Init)?;
    fake::with(|s| (s.init, s.started) = (true, true));
    Ok(())
}
/// `esp_wifi_get_mode() != ESP_ERR_WIFI_NOT_INIT`.
pub fn is_init() -> bool {
    fake::with(|s| s.init)
}
pub fn set_mode_sta() -> EspResult {
    fake::call(fake::Call::SetModeSta)
}
/// Fine to call while started.
pub fn start() -> EspResult {
    fake::call(fake::Call::Start)?;
    fake::with(|s| s.started = true);
    Ok(())
}
/// Stops the radio but keeps the driver and its buffers. Can block for 5 s.
pub fn stop() -> EspResult {
    fake::call(fake::Call::Stop)?;
    fake::with(|s| s.started = false);
    Ok(())
}
/// Frees the driver and its memory. `WIFI_NOT_INIT` if it is not up, `WIFI_NOT_STOPPED` before [`stop`]. After an
/// error the driver is still up, so the next call tries again.
pub fn deinit() -> EspResult {
    fake::call(fake::Call::Deinit)?;
    if !is_init() {
        return Err(EspErr::WIFI_NOT_INIT);
    }
    if fake::with(|s| s.started) {
        return Err(EspErr::WIFI_NOT_STOPPED);
    }
    fake::with(|s| (s.init, s.started) = (false, false));
    Ok(())
}
/// `esp_wifi_set_ps(WIFI_PS_NONE)`.
pub fn set_ps_none() -> EspResult {
    fake::call(fake::Call::SetPsNone)
}
/// Unit: 0.25 dBm.
pub fn set_max_tx_power(quarter_dbm: i8) -> EspResult {
    fake::call(fake::Call::SetMaxTxPower(quarter_dbm))
}
pub fn set_country(country: &WifiCountry) -> EspResult {
    fake::call(fake::Call::SetCountry(*country))
}
/// Primary channel, without a secondary one.
pub fn set_channel(channel: u8) -> EspResult {
    let result = fake::call(fake::Call::SetChannel(channel));
    super::espnow::fake::record(super::espnow::fake::Event::SetChannel { channel, result });
    result?;
    fake::with(|s| s.channel = channel);
    Ok(())
}

pub mod fake {
    use super::*;
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Call {
        Init,
        SetModeSta,
        Start,
        Stop,
        Deinit,
        SetPsNone,
        SetMaxTxPower(i8),
        SetCountry(WifiCountry),
        SetChannel(u8),
    }
    #[derive(Clone, Debug)]
    pub struct State {
        pub init: bool,
        pub started: bool,
        /// Last accepted channel, 0 at first.
        pub channel: u8,
        /// Every call since the last reset, also the failed ones.
        pub calls: Vec<Call>,
        /// Calls that fail, until removed.
        pub fail: Vec<(Call, EspErr)>,
    }
    const NEW: State = State { init: false, started: false, channel: 0, calls: Vec::new(), fail: Vec::new() };
    static STATE: Mutex<State> = Mutex::new(NEW);

    pub fn reset() {
        with(|s| *s = NEW);
    }
    /// Reads or changes the fake driver.
    pub fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
        f(&mut STATE.lock().unwrap_or_else(|e| e.into_inner()))
    }
    pub(super) fn call(call: Call) -> EspResult {
        with(|s| {
            s.calls.push(call);
            s.fail.iter().find(|f| f.0 == call).map_or(Ok(()), |f| Err(f.1))
        })
    }
}
