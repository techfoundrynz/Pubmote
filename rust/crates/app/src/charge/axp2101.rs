//! AXP2101 power chip. The register sequences are those of XPowersLib 0.3.1 and
//! `charge_driver_axp2101.cpp`; `tests/pmu_trace_test.rs` compares them.
use super::charge_driver::RemotePowerState;
use super::registers::Registers;
use crate::modules::telemetry_types::RemoteChargeState;
use pm_board as board;
use pm_hal::{EspErr, EspResult};

const TAG: &core::ffi::CStr = c"PUBREMOTE-CHARGE_DRIVER_AXP2101";

const REGISTERS: Registers = Registers(0x34);
const REG_STATUS1: u8 = 0x00;
const REG_STATUS2: u8 = 0x01;
const REG_CHIP: u8 = 0x03;
const REG_CHARGE_GAUGE_WATCHDOG: u8 = 0x18;
const REG_WATCHDOG: u8 = 0x19;
const REG_POWER_DOWN_VOLTAGE: u8 = 0x24;
const REG_ADC_CHANNELS: u8 = 0x30;
const REG_BATTERY_VOLTAGE_HIGH: u8 = 0x34;
const REG_BATTERY_VOLTAGE_LOW: u8 = 0x35;
const REG_INTERRUPTS3: u8 = 0x42;
const REG_TS_PIN: u8 = 0x50;
const REG_CHARGE_CURRENT: u8 = 0x62;
const REG_CHARGE_VOLTAGE: u8 = 0x64;
const CHIP_ID: i32 = 0x4A;

/// `begin` and `init` of XPowersLib do the same: check the chip, no thermistor.
async fn check_chip() -> bool {
    if REGISTERS.read(REG_CHIP).await != CHIP_ID {
        return false;
    }
    // TS pin is the external fixed input and doesn't affect the charger.
    REGISTERS.update_unchecked(REG_TS_PIN, |v| v & 0xF0 | 0x10).await;
    REGISTERS.clear_bit(REG_ADC_CHANNELS, 1).await;
    true
}
async fn set_watchdog_interrupt(on: bool) {
    REGISTERS.update_unchecked(REG_INTERRUPTS3, |v| if on { v | 0x80 } else { v & !0x80 }).await;
}
async fn enable_watchdog() {
    REGISTERS.set_bit(REG_CHARGE_GAUGE_WATCHDOG, 0).await;
    set_watchdog_interrupt(true).await;
}
async fn disable_watchdog() {
    set_watchdog_interrupt(false).await;
    REGISTERS.clear_bit(REG_CHARGE_GAUGE_WATCHDOG, 0).await;
}

async fn axp2101_init() -> EspResult {
    if !check_chip().await {
        pm_hal::loge!(TAG, "Failed to initialize AXP2101");
        return Err(EspErr::FAIL);
    }
    check_chip().await;
    // Low voltage protection
    const VOFF: i32 = (board::MIN_BATTERY_VOLTAGE as i32 - 2600) / 100;
    const { assert!(VOFF >= 0 && VOFF <= 7 && board::MIN_BATTERY_VOLTAGE % 100 == 0) };
    REGISTERS.update(REG_POWER_DOWN_VOLTAGE, |v| v & 0xF8 | VOFF).await;
    REGISTERS.update(REG_CHARGE_VOLTAGE, |v| v & 0xF8 | 3).await; // 4.2 V
    REGISTERS.update(REG_CHARGE_CURRENT, |v| v & 0xE0 | 16).await; // 1000 mA
    enable_watchdog().await;
    pm_hal::logi!(TAG, "AXP2101 initialized successfully");
    Ok(())
}

pub async fn axp2101_charge_driver_init() -> EspResult {
    pm_hal::logi!(TAG, "Initializing AXP2101 charge driver");
    axp2101_init().await?;
    pm_hal::logi!(TAG, "AXP2101 charge driver initialized successfully");
    Ok(())
}

pub async fn axp2101_get_power_state() -> RemotePowerState {
    REGISTERS.set_bit(REG_WATCHDOG, 3).await; // Feed the watchdog.
    let mut state = RemotePowerState::EMPTY;
    // Bit 3 of the first status register: a battery is connected.
    if REGISTERS.bit(REG_STATUS1, 3).await {
        let high = REGISTERS.read(REG_BATTERY_VOLTAGE_HIGH).await;
        let low = REGISTERS.read(REG_BATTERY_VOLTAGE_LOW).await;
        state.voltage = if high == -1 || low == -1 { 0 } else { ((high & 0x1F) << 8 | low) as u16 };
    }
    // The chip has no charge current reading, so `current` stays 0.
    state.charge_state = match REGISTERS.read(REG_STATUS2).await {
        -1 => RemoteChargeState::NotCharging, // XPowersLib reports "stopped".
        value => match value & 0x07 {
            1..=3 => RemoteChargeState::Charging, // Pre-charge, constant current, constant voltage
            4 => RemoteChargeState::Done,
            5 => RemoteChargeState::NotCharging,
            _ => RemoteChargeState::Unknown,
        },
    };
    state.is_powered = !REGISTERS.bit(REG_STATUS2, 3).await && REGISTERS.bit(REG_STATUS1, 5).await;
    // C has a debug log line here with more register reads. It is not in the
    // firmware: the highest compiled log level is "info".
    state
}

pub async fn axp2101_disable_watchdog() {
    disable_watchdog().await;
    pm_hal::logi!(TAG, "AXP2101 watchdog disabled");
}
pub async fn axp2101_enable_watchdog() {
    enable_watchdog().await;
    pm_hal::logi!(TAG, "AXP2101 watchdog enabled");
}
pub async fn axp2101_charge_driver_deinit() {
    // The watchdog enabled in init must not keep running (and firing) while
    // nothing is awake to feed it
    disable_watchdog().await;
    pm_hal::logi!(TAG, "AXP2101 deinitialized (watchdog disabled)");
}
