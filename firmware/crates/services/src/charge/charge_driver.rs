//! One interface for the three battery and charger variants of the boards.
use crate::charge::adc;
use crate::i2c::{i2c_read, i2c_write};
use core::sync::atomic::{AtomicBool, Ordering::SeqCst};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, mutex::Mutex};
use embedded_hal_async::i2c::{ErrorType, I2c, Operation};
use pm_board as board;
pub use pm_core::battery::{RemotePowerState, battery_mv_to_percent};
use pm_core::telemetry_types::RemoteChargeState;
pub use pm_drivers::sy6970::ChargeDiagnostics;
use pm_drivers::{
    ChargerError,
    axp2101::Axp2101,
    sy6970::{Sy6970, Sy6970Config},
};
use pm_hal::{EspErr, EspResult, sync::Critical, time};

const TAG: &core::ffi::CStr = c"PUBMOTE-CHARGE-DRIVER";

/// The variants. A board has exactly one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Charger {
    Sy6970,
    Axp2101,
    /// No charger chip: only the battery voltage from an ADC pin.
    Adc,
}
const CHARGER: Charger = if board::PMU_SY6970 {
    Charger::Sy6970
} else if board::PMU_AXP2101 {
    Charger::Axp2101
} else {
    Charger::Adc
};

/// The bus for the chargers. Unlike `pm_hal::bus::I2cBus` it logs each failed transfer.
pub struct ChargerBus;
impl ErrorType for ChargerBus {
    type Error = EspErr;
}
impl I2c for ChargerBus {
    /// Only transfers of registers: the first byte is the register.
    async fn transaction(&mut self, address: u8, operations: &mut [Operation<'_>]) -> EspResult {
        match operations {
            [Operation::Write([register]), Operation::Read(data)] => i2c_read(address, *register, data, 500).await,
            [Operation::Write([register, data @ ..])] => i2c_write(address, *register, data, 500).await,
            _ => Err(EspErr::NOT_SUPPORTED),
        }
    }
}
type Shared<T> = Mutex<CriticalSectionRawMutex, T>;
static SY6970: Shared<Sy6970<ChargerBus>> = Mutex::new(Sy6970::new(
    ChargerBus,
    Sy6970Config {
        dpdm_detect: board::SY6970_DPDM_DETECT != 0,
        ir_comp_mohm: board::SY6970_IR_COMP_MOHM as u8,
        ir_comp_clamp_mv: board::SY6970_IR_COMP_CLAMP_MV as u8,
    },
));
static AXP2101: Shared<Axp2101<ChargerBus>> = Mutex::new(Axp2101::new(ChargerBus, board::MIN_BATTERY_VOLTAGE));

/// A copy for the UI. It is empty until the power task has read the first one.
static DIAGNOSTICS: Critical<ChargeDiagnostics> = Critical::new(ChargeDiagnostics::EMPTY);
static DIAGNOSTICS_REQUESTED: AtomicBool = AtomicBool::new(false);

fn to_esp(result: Result<(), ChargerError>) -> EspResult {
    result.map_err(|error| match error {
        ChargerError::NoAnswer => EspErr::FAIL,
        ChargerError::UsbConnected => EspErr::INVALID_STATE,
    })
}

const PMU_INIT_ATTEMPTS: u32 = 3;
const PMU_INIT_RETRY_DELAY_MS: u32 = 10;

/// One failed transfer must not reboot the remote. Repeating is safe: both chip
/// drivers only fail on the chip ID read, before they configure anything.
async fn init_pmu_with_retry(init: impl AsyncFn() -> EspResult) -> EspResult {
    let mut result = init().await;
    for attempt in 1..PMU_INIT_ATTEMPTS {
        if result.is_ok() {
            break;
        }
        pm_hal::logw!(TAG, "Charger init attempt {attempt} of {PMU_INIT_ATTEMPTS} failed, retrying");
        time::delay_ticks(PMU_INIT_RETRY_DELAY_MS).await;
        result = init().await;
    }
    result
}
pub async fn charge_driver_init() -> EspResult {
    charge_driver_init_for(CHARGER).await
}
/// Public for the tests, which run all variants.
pub async fn charge_driver_init_for(charger: Charger) -> EspResult {
    pm_hal::logi!(TAG, "Init charge driver");
    match charger {
        Charger::Sy6970 => init_pmu_with_retry(async || to_esp(SY6970.lock().await.init().await)).await,
        Charger::Axp2101 => init_pmu_with_retry(async || to_esp(AXP2101.lock().await.init().await)).await,
        Charger::Adc => adc::adc_charge_driver_init(),
    }
}
/// Wake-only status read and IRQ acknowledgement, without configuring the
/// charger. `None`: unsupported or failed; use the normal setup then.
pub async fn charge_driver_probe_wake_power() -> Option<bool> {
    if board::PMU_SY6970 { SY6970.lock().await.probe_wake_power().await } else { None }
}
pub async fn get_power_state() -> RemotePowerState {
    match CHARGER {
        Charger::Sy6970 => {
            let mut charger = SY6970.lock().await;
            let state = charger.power_state().await;
            if DIAGNOSTICS_REQUESTED.swap(false, SeqCst) {
                DIAGNOSTICS.set(charger.diagnostics().await);
            }
            state
        }
        Charger::Axp2101 => AXP2101.lock().await.power_state().await,
        Charger::Adc => adc::adc_get_power_state().await,
    }
}
/// The latest cached sample; also asks the power task for a new one.
/// `sample_ms` is 0 while the first read is pending. `None` when the board does
/// not support it.
pub fn charge_driver_get_diagnostics() -> Option<ChargeDiagnostics> {
    board::PMU_SY6970.then(|| {
        DIAGNOSTICS_REQUESTED.store(true, SeqCst);
        DIAGNOSTICS.get()
    })
}
pub fn charge_state_to_string(state: RemoteChargeState) -> &'static str {
    match state {
        RemoteChargeState::NotCharging => "Discharging",
        RemoteChargeState::Charging => "Charging",
        RemoteChargeState::Done => "Complete",
        RemoteChargeState::Unknown => "Unknown",
        RemoteChargeState::SlowWarm => "Charging slowly",
        RemoteChargeState::PausedWarm => "Paused while warm",
        RemoteChargeState::PausedCold => "Paused while cold",
        RemoteChargeState::NoBattery => "Battery not detected",
    }
}

pub async fn disable_watchdog() {
    match CHARGER {
        Charger::Sy6970 => SY6970.lock().await.set_watchdog(false).await,
        Charger::Axp2101 => AXP2101.lock().await.set_watchdog(false).await,
        Charger::Adc => pm_hal::logw!(TAG, "Watchdog not supported by ADC driver"),
    }
}
pub async fn enable_watchdog() {
    match CHARGER {
        Charger::Sy6970 => SY6970.lock().await.set_watchdog(true).await,
        Charger::Axp2101 => AXP2101.lock().await.set_watchdog(true).await,
        Charger::Adc => pm_hal::logw!(TAG, "Watchdog not supported by ADC driver"),
    }
}
/// Cuts the battery off when it is empty. Only the SY6970 can do that.
pub async fn enter_protection_mode() {
    if board::PMU_SY6970 {
        let _ = SY6970.lock().await.enter_protection_mode().await;
    }
}
/// Puts the PMU into its lowest-power state ahead of deep sleep.
pub async fn charge_driver_deinit() {
    match CHARGER {
        Charger::Sy6970 => SY6970.lock().await.deinit().await,
        Charger::Axp2101 => AXP2101.lock().await.deinit().await,
        Charger::Adc => {}
    }
}
pub const fn charge_driver_supports_shipping_mode() -> bool {
    board::PMU_SY6970
}
pub async fn charge_driver_enter_shipping_mode() -> EspResult {
    if board::PMU_SY6970 {
        to_esp(SY6970.lock().await.enter_protection_mode().await)
    } else {
        Err(EspErr::NOT_SUPPORTED)
    }
}
