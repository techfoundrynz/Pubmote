//! AXP2101 power chip. The register sequences are those of XPowersLib 0.3.1 and
//! `charge_driver_axp2101.cpp`; `tests/pmu_trace_test.rs` compares them.
use crate::{ChargerError, charger_registers::Registers};
use embedded_hal_async::i2c::I2c;
use pm_core::{battery::RemotePowerState, telemetry_types::RemoteChargeState};

const TAG: &core::ffi::CStr = c"PUBREMOTE-CHARGE_DRIVER_AXP2101";

const ADDRESS: u8 = 0x34;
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

pub struct Axp2101<I> {
    registers: Registers<I>,
    /// Steps of 100 mV above 2600 mV.
    power_down_steps: i32,
}
impl<I: I2c> Axp2101<I> {
    /// Turns the system off below `min_battery_mv`: 2600 to 3300 in steps of 100.
    pub const fn new(i2c: I, min_battery_mv: u16) -> Self {
        assert!(min_battery_mv >= 2600 && min_battery_mv <= 3300 && min_battery_mv % 100 == 0);
        Axp2101 { registers: Registers::new(i2c, ADDRESS), power_down_steps: (min_battery_mv as i32 - 2600) / 100 }
    }
    /// `begin` and `init` of XPowersLib do the same: check the chip, no thermistor.
    async fn check_chip(&mut self) -> bool {
        if self.registers.read(REG_CHIP).await != CHIP_ID {
            return false;
        }
        // TS pin is the external fixed input and doesn't affect the charger.
        self.registers.update_unchecked(REG_TS_PIN, |v| v & 0xF0 | 0x10).await;
        self.registers.clear_bit(REG_ADC_CHANNELS, 1).await;
        true
    }
    async fn set_watchdog_interrupt(&mut self, on: bool) {
        self.registers.update_unchecked(REG_INTERRUPTS3, |v| if on { v | 0x80 } else { v & !0x80 }).await;
    }
    async fn enable_watchdog(&mut self) {
        self.registers.set_bit(REG_CHARGE_GAUGE_WATCHDOG, 0).await;
        self.set_watchdog_interrupt(true).await;
    }
    async fn disable_watchdog(&mut self) {
        self.set_watchdog_interrupt(false).await;
        self.registers.clear_bit(REG_CHARGE_GAUGE_WATCHDOG, 0).await;
    }

    async fn configure(&mut self) -> Result<(), ChargerError> {
        if !self.check_chip().await {
            pm_hal::loge!(TAG, "Failed to initialize AXP2101");
            return Err(ChargerError::NoAnswer);
        }
        self.check_chip().await;
        // Low voltage protection
        let voff = self.power_down_steps;
        self.registers.update(REG_POWER_DOWN_VOLTAGE, |v| v & 0xF8 | voff).await;
        self.registers.update(REG_CHARGE_VOLTAGE, |v| v & 0xF8 | 3).await; // 4.2 V
        self.registers.update(REG_CHARGE_CURRENT, |v| v & 0xE0 | 16).await; // 1000 mA
        self.enable_watchdog().await;
        pm_hal::logi!(TAG, "AXP2101 initialized successfully");
        Ok(())
    }

    pub async fn init(&mut self) -> Result<(), ChargerError> {
        pm_hal::logi!(TAG, "Initializing AXP2101 charge driver");
        self.configure().await?;
        pm_hal::logi!(TAG, "AXP2101 charge driver initialized successfully");
        Ok(())
    }

    pub async fn power_state(&mut self) -> RemotePowerState {
        self.registers.set_bit(REG_WATCHDOG, 3).await; // Feed the watchdog.
        let mut state = RemotePowerState::EMPTY;
        // Bit 3 of the first status register: a battery is connected.
        if self.registers.bit(REG_STATUS1, 3).await {
            let high = self.registers.read(REG_BATTERY_VOLTAGE_HIGH).await;
            let low = self.registers.read(REG_BATTERY_VOLTAGE_LOW).await;
            state.voltage = if high == -1 || low == -1 { 0 } else { ((high & 0x1F) << 8 | low) as u16 };
        }
        // The chip has no charge current reading, so `current` stays 0.
        state.charge_state = match self.registers.read(REG_STATUS2).await {
            -1 => RemoteChargeState::NotCharging, // XPowersLib reports "stopped".
            value => match value & 0x07 {
                1..=3 => RemoteChargeState::Charging, // Pre-charge, constant current, constant voltage
                4 => RemoteChargeState::Done,
                5 => RemoteChargeState::NotCharging,
                _ => RemoteChargeState::Unknown,
            },
        };
        state.is_powered = !self.registers.bit(REG_STATUS2, 3).await && self.registers.bit(REG_STATUS1, 5).await;
        // C has a debug log line here with more register reads. It is not in the
        // firmware: the highest compiled log level is "info".
        state
    }

    pub async fn set_watchdog(&mut self, on: bool) {
        if on {
            self.enable_watchdog().await;
        } else {
            self.disable_watchdog().await;
        }
        pm_hal::logi!(TAG, "AXP2101 watchdog {}", if on { "enabled" } else { "disabled" });
    }
    pub async fn deinit(&mut self) {
        // The watchdog enabled in init must not keep running (and firing) while
        // nothing is awake to feed it
        self.disable_watchdog().await;
        pm_hal::logi!(TAG, "AXP2101 deinitialized (watchdog disabled)");
    }
}
