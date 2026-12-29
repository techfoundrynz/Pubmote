//! The start and stop of the Wi-Fi driver itself. ESP-NOW and
//! the station share it. See `host/wifi_core.rs` for the contract.
//!
//! `esp-radio` owns the driver: its init tables, tasks and interrupts. The rest
//! calls the driver blob directly, because `esp-radio` cannot set a country with
//! a channel range or report stop errors.
//!
//! `esp-radio` does not clean up after a start that fails half-way, and forgets the
//! driver after a stop that fails. ESP-IDF does better, and so does this module,
//! without changes to `esp-radio`: the linker sends its calls of the driver through
//! the functions in [`between`].
use super::{
    exec, heap, phy_cal,
    phy_track::{self, Radio},
    wifi_sta,
};
use crate::{EspErr, EspResult, sync::Mutex, types::WifiCountry};
use core::sync::atomic::{AtomicU8, Ordering::SeqCst};
use esp_hal::peripherals::WIFI;
use esp_radio::wifi::{ControllerConfig, WifiController, WifiError};
use esp_wifi_sys_esp32s3::include as sys;

const TAG: &core::ffi::CStr = c"wifi_init";
static CONTROLLER: Mutex<Option<WifiController<'static>>> = Mutex::new(None);

/// Runs `f` with the controller, for scan, join and network frames.
/// `WIFI_NOT_INIT` while the driver is down.
pub fn with_controller<R>(f: impl FnOnce(&mut WifiController<'static>) -> R) -> EspResult<R> {
    CONTROLLER.lock().as_mut().map(f).ok_or(EspErr::WIFI_NOT_INIT)
}

pub(crate) fn wifi_error(error: WifiError) -> EspErr {
    match error {
        WifiError::OutOfMemory => EspErr::NO_MEM,
        WifiError::InvalidArguments => EspErr::INVALID_ARG,
        WifiError::Unsupported => EspErr::NOT_SUPPORTED,
        WifiError::InvalidSsid => EspErr::WIFI_SSID,
        WifiError::InvalidPassword => EspErr::WIFI_PASSWORD,
        WifiError::NotConnected => EspErr::WIFI_NOT_CONNECT,
        WifiError::InUse => EspErr::INVALID_STATE,
        _ => EspErr::FAIL,
    }
}

pub fn init() -> EspResult {
    let mut controller = CONTROLLER.lock();
    if controller.is_some() {
        return Ok(());
    }
    // The driver table in esp-radio has no static TX buffers, so frames come from the heap.
    let config = ControllerConfig::default()
        .with_static_rx_buf_num(4)
        .with_dynamic_rx_buf_num(16)
        .with_dynamic_tx_buf_num(16)
        .with_rx_queue_size(16)
        .with_tx_queue_size(16)
        .with_rx_ba_win(6)
        .with_espnow_max_encrypt_num(7);
    phy_cal::load();
    // SAFETY: only this module uses the peripheral, and `CONTROLLER` holds the
    // one controller made from it.
    let wifi = unsafe { WIFI::steal() };
    PHASE.store(STARTING, SeqCst);
    let started = heap::start_driver(|| WifiController::new(wifi, config).map_err(wifi_error));
    PHASE.store(NORMAL, SeqCst);
    *controller = Some(started?);
    drop(controller);
    wifi_sta::receive_frames();
    phy_cal::store();
    follow_temperature();
    Ok(())
}
/// Without the timer, the radio still works. It only drifts.
fn follow_temperature() {
    if let Err(error) = phy_track::start(Radio::Wifi) {
        loge!(TAG, "no temperature tracking ({:#x})", error.0);
    }
}
pub fn is_init() -> bool {
    CONTROLLER.lock().is_some()
}
pub fn set_mode_sta() -> EspResult {
    // SAFETY: plain driver call, checked by the driver itself.
    EspErr::check(unsafe { sys::esp_wifi_set_mode(sys::wifi_mode_t_WIFI_MODE_STA) })
}
pub fn start() -> EspResult {
    // SAFETY: as above.
    EspErr::check(unsafe { sys::esp_wifi_start() })?;
    follow_temperature();
    Ok(())
}
pub fn stop() -> EspResult {
    phy_track::stop(Radio::Wifi);
    // The driver waits up to 5 s for its last frames.
    // SAFETY: as above.
    let stopped = EspErr::check(exec::without_watchdog(|| unsafe { sys::esp_wifi_stop() }));
    // SAFETY: only reads the state of the driver.
    if stopped.is_err() && unsafe { esp_wifi_get_user_init_flag_internal() } != 0 {
        follow_temperature();
    }
    stopped
}
pub fn deinit() -> EspResult {
    let mut controller = CONTROLLER.lock();
    if controller.is_none() {
        return Err(EspErr::WIFI_NOT_INIT);
    }
    // After an error the driver is still there, with its power. The next call tries again.
    tear_down()?;
    PHASE.store(GONE, SeqCst);
    // Only the power, the clocks and the interrupts are left for `esp-radio`.
    *controller = None;
    PHASE.store(NORMAL, SeqCst);
    Ok(())
}
unsafe extern "C" {
    // Private to the driver and ESP-IDF. Not 0 while it is started.
    fn esp_wifi_get_user_init_flag_internal() -> u8;
}
/// Ends the driver. The caller turns the power off.
fn tear_down() -> EspResult {
    // SAFETY: plain driver calls, in the order of ESP-IDF. Without a callback no new frame arrives, and the
    // received ones are given back while the driver still exists.
    unsafe {
        if esp_wifi_get_user_init_flag_internal() != 0 {
            loge!(TAG, "Wi-Fi not stop");
            return Err(EspErr::WIFI_NOT_STOPPED);
        }
        sys::esp_wifi_internal_reg_rxcb(sys::wifi_interface_t_WIFI_IF_STA, None);
        sys::esp_wifi_internal_reg_rxcb(sys::wifi_interface_t_WIFI_IF_AP, None);
        wifi_sta::drop_frames();
        sys::esp_supplicant_deinit();
        EspErr::check(sys::esp_wifi_deinit_internal())
            .inspect_err(|error| loge!(TAG, "Failed to deinit Wi-Fi driver ({:#x})", error.0))
    }
}

/// What [`between`] does with the calls of `esp-radio`.
static PHASE: AtomicU8 = AtomicU8::new(NORMAL);
/// It passes them on.
const NORMAL: u8 = 0;
/// It also cleans up after the first one that fails, while the radio still has power.
const STARTING: u8 = 1;
/// The driver is gone already: it lets the calls that would stop it succeed.
const GONE: u8 = 2;

/// Gets the result of each driver call that can fail in `WifiController::new`.
fn after_start_step(code: i32) -> i32 {
    if code != 0 && PHASE.compare_exchange(STARTING, NORMAL, SeqCst, SeqCst).is_ok() {
        // Was it started already?
        let _ = stop();
        if let Err(error) = tear_down() {
            loge!(TAG, "Failed to deinit Wi-Fi ({:#x})", error.0);
        }
        PHASE.store(GONE, SeqCst);
    }
    code
}
/// For `--wrap` in `firmware/build.rs`: a call of `f` arrives at `__wrap_f`, and `__real_f` is the driver.
mod between {
    use super::*;
    macro_rules! functions {
        ($($kind:ident $wrap:ident $real:ident($($arg:ident: $type:ty),*);)*) => {
            unsafe extern "C" { $(fn $real($($arg: $type),*) -> i32;)* }
            $(
                #[unsafe(no_mangle)]
                unsafe extern "C" fn $wrap($($arg: $type),*) -> i32 {
                    // SAFETY: the arguments are those of the caller.
                    functions!($kind unsafe { $real($($arg),*) })
                }
            )*
        };
        (start $call:expr) => { after_start_step($call) };
        (stop $call:expr) => { if PHASE.load(SeqCst) == GONE { 0 } else { $call } };
    }
    functions! {
        start __wrap_esp_wifi_init_internal __real_esp_wifi_init_internal(config: *const sys::wifi_init_config_t);
        start __wrap_esp_wifi_set_mode __real_esp_wifi_set_mode(mode: sys::wifi_mode_t);
        start __wrap_esp_supplicant_init __real_esp_supplicant_init();
        start __wrap_esp_wifi_set_tx_done_cb __real_esp_wifi_set_tx_done_cb(done: sys::wifi_tx_done_cb_t);
        start __wrap_esp_wifi_internal_reg_rxcb
            __real_esp_wifi_internal_reg_rxcb(interface: sys::wifi_interface_t, received: sys::wifi_rxcb_t);
        start __wrap_esp_wifi_start __real_esp_wifi_start();
        stop __wrap_esp_wifi_stop __real_esp_wifi_stop();
        stop __wrap_esp_wifi_internal_set_mac_sleep __real_esp_wifi_internal_set_mac_sleep(enable: bool);
        stop __wrap_esp_wifi_deinit_internal __real_esp_wifi_deinit_internal();
        stop __wrap_esp_supplicant_deinit __real_esp_supplicant_deinit();
    }
}
pub fn set_ps_none() -> EspResult {
    // SAFETY: as above.
    EspErr::check(unsafe { sys::esp_wifi_set_ps(sys::wifi_ps_type_t_WIFI_PS_NONE) })
}
pub fn set_max_tx_power(quarter_dbm: i8) -> EspResult {
    // SAFETY: as above.
    EspErr::check(unsafe { sys::esp_wifi_set_max_tx_power(quarter_dbm) })
}
pub fn set_country(country: &WifiCountry) -> EspResult {
    let raw = sys::wifi_country_t {
        cc: [country.code[0] as _, country.code[1] as _, 0],
        schan: country.first_channel,
        nchan: country.channels,
        max_tx_power: 0,
        policy: if country.manual {
            sys::wifi_country_policy_t_WIFI_COUNTRY_POLICY_MANUAL
        } else {
            sys::wifi_country_policy_t_WIFI_COUNTRY_POLICY_AUTO
        },
    };
    // SAFETY: the driver copies the record.
    EspErr::check(unsafe { sys::esp_wifi_set_country(&raw) })
}
pub fn set_channel(channel: u8) -> EspResult {
    // SAFETY: as above.
    EspErr::check(unsafe { sys::esp_wifi_set_channel(channel, sys::wifi_second_chan_t_WIFI_SECOND_CHAN_NONE) })
}
