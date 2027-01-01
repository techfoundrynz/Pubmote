//! SY6970 charger. The register sequences follow XPowersLib 0.3.1; `tests/pmu_trace_test.rs` checks every
//! transfer.
use crate::{ChargerError, charger_registers::Registers};
use embassy_time::Instant;
use embedded_hal_async::i2c::I2c;
use pm_core::{battery::RemotePowerState, telemetry_types::RemoteChargeState};

const TAG: &core::ffi::CStr = c"PUBMOTE-CHARGE_DRIVER_SY6970";

const ADDRESS: u8 = 0x6A;
const REG_INPUT_LIMIT: u8 = 0x00;
const REG_ADC: u8 = 0x02;
const REG_CONTROL: u8 = 0x03;
const REG_CHARGE_CURRENT: u8 = 0x04;
const REG_PRECHARGE: u8 = 0x05;
const REG_CHARGE_VOLTAGE: u8 = 0x06;
const REG_WATCHDOG: u8 = 0x07;
const REG_IR_COMPENSATION: u8 = 0x08;
const REG_BATFET: u8 = 0x09;
const REG_STATUS: u8 = 0x0B;
const REG_FAULT: u8 = 0x0C;
const REG_BATTERY_VOLTAGE: u8 = 0x0E;
const REG_ADC_TEMPERATURE: u8 = 0x10;
const REG_ADC_CURRENT: u8 = 0x12;
const REG_LIMITS: u8 = 0x13;
const REG_CHIP: u8 = 0x14;
/// PG_STAT in REG0B.
const POWER_GOOD: i32 = 0x04;
const CHARGE_CURRENT_MA: i32 = 1024;
/// The temperature in REG0C: below about 0 °C and above 60 °C. The chip stops charging by itself.
const COLD: i32 = 5;
const HOT: i32 = 6;
/// The temperature in REG10: 50 °C and 47 °C. Lower is warmer.
const WARM_NTC: i32 = 43;
const COOLED_NTC: i32 = 48;
/// Without a battery the chip still shows about 4.2 V while it charges. So after this long without a current,
/// charging stops for `TEST_MS`, and the voltage shows whether there is one.
const NO_CURRENT_MS: u64 = 5_000;
const TEST_MS: u64 = 1_500;
const NEXT_TEST_MS: u64 = 60_000;
/// How long charging stays off without a battery. A battery that cut itself off when empty needs a current to return.
const RETRY_MS: u64 = 30_000;

/// The board settings of the driver.
#[derive(Clone, Copy, Debug)]
pub struct Sy6970Config {
    /// Boards that leave the charger's DP/DM pins unconnected must not detect:
    /// detection can only guess there, and its result replaces the input limit.
    pub dpdm_detect: bool,
    /// IR compensation raises the voltage at the BAT pin above the charge target.
    /// Only safe when the resistance between that pin and the cell is known.
    pub ir_comp_mohm: u8,
    pub ir_comp_clamp_mv: u8,
}
/// `registers`: -1 means a register could not be read. REG0C is sampled by
/// `power_state` only, because reading it acknowledges latched charger faults.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ChargeDiagnostics {
    pub chip: &'static str,
    pub registers: [i16; 0x15],
    pub fault_latched: i16,
    pub fault_current: i16,
    pub fault_sample_ms: u32,
    /// 0: no sample yet.
    pub sample_ms: u32,
    pub last_fault: i16,
    pub last_fault_ms: u32,
}
impl ChargeDiagnostics {
    /// In °C, from the sensor on the board. None without a conversion.
    pub fn temperature(&self) -> Option<i32> {
        // REG10 each 10 °C from 0 °C on, for the resistors of the datasheet and a 103AT sensor.
        const CURVE: [i32; 9] = [112, 102, 89, 74, 59, 43, 29, 16, 5];
        let ntc = i32::from(self.registers[REG_ADC_TEMPERATURE as usize]);
        if ntc < 0 || ntc & 0x7F == 0 {
            return None;
        }
        let ntc = (ntc & 0x7F).clamp(CURVE[8], CURVE[0]);
        let step = CURVE.windows(2).position(|pair| ntc >= pair[1])?;
        let (cooler, warmer) = (CURVE[step], CURVE[step + 1]);
        Some(step as i32 * 10 + (cooler - ntc) * 10 / (cooler - warmer))
    }
    pub const EMPTY: Self = ChargeDiagnostics {
        chip: "SY6970",
        registers: [-1; 0x15],
        fault_latched: -1,
        fault_current: -1,
        fault_sample_ms: 0,
        sample_ms: 0,
        last_fault: 0,
        last_fault_ms: 0,
    };
}
#[derive(Clone, Copy)]
struct Faults {
    latched: i32,
    current: i32,
    sample_ms: u32,
    last: i32,
    last_ms: u32,
}

pub struct Sy6970<I> {
    registers: Registers<I>,
    config: Sy6970Config,
    faults: Faults,
    /// The last REG0B and the last two REG0C values, to log changes once.
    power_status: i32,
    logged_faults: (i32, i32),
    /// While it is warm.
    slow: bool,
    no_battery: bool,
    /// Since when charging is off to look for the battery.
    test_since: Option<u64>,
    next_test: u64,
}

fn now_ms() -> u32 {
    Instant::now().as_millis() as u32
}

impl<I: I2c> Sy6970<I> {
    pub const fn new(i2c: I, config: Sy6970Config) -> Self {
        Sy6970 {
            registers: Registers::new(i2c, ADDRESS),
            config,
            faults: Faults { latched: -1, current: -1, sample_ms: 0, last: 0, last_ms: 0 },
            power_status: -1,
            logged_faults: (0, 0),
            slow: false,
            no_battery: false,
            test_since: None,
            next_test: 0,
        }
    }
    pub async fn probe_wake_power(&mut self) -> Option<bool> {
        // PG_STAT is valid with the ADC off. Two REG0C reads acknowledge the latched
        // and current IRQ without restarting DPDM, charging, ADC or watchdog timers.
        let mut status = [0; 3];
        for (value, register) in status.iter_mut().zip([REG_STATUS, REG_FAULT, REG_FAULT]) {
            *value = self.registers.read_within(register, 20).await;
            if *value < 0 {
                return None;
            }
        }
        Some(status[0] & POWER_GOOD != 0)
    }

    /// Checks the chip and turns its watchdog off.
    async fn check_chip(&mut self) -> bool {
        if self.registers.read(REG_CHIP).await & 0x03 != 0 {
            return false;
        }
        self.set_watchdog_timer(0).await;
        true
    }
    /// The two watchdog bits of REG07: 0 is off, 1 is 40 seconds.
    async fn set_watchdog_timer(&mut self, timer: i32) {
        self.registers.update_unchecked(REG_WATCHDOG, |v| v & 0xCF | timer << 4).await;
    }

    async fn set_ir_compensation(&mut self, resistance_mohm: u8, clamp_mv: u8) -> Result<(), ChargerError> {
        if resistance_mohm > 140 {
            pm_hal::loge!(TAG, "Error: Resistance too high, max 140mΩ");
            return Err(ChargerError::NoAnswer);
        }
        if clamp_mv > 224 {
            pm_hal::loge!(TAG, "Error: Clamp too high, max 224mV");
            return Err(ChargerError::NoAnswer);
        }
        let bat_comp = (resistance_mohm / 20) as i32;
        let vclamp = (clamp_mv / 32) as i32;
        // Update only the IR compensation bits.
        if !self.registers.update(REG_IR_COMPENSATION, |v| v & 0x03 | bat_comp << 5 | vclamp << 2).await {
            return Err(ChargerError::NoAnswer);
        }
        pm_hal::logi!(TAG, "IR Compensation set: {}mΩ, Clamp: {}mV\n", bat_comp * 20, vclamp * 32);
        Ok(())
    }

    /// Turns the battery switch off (BATFET). Refused while USB power is present.
    pub async fn enter_protection_mode(&mut self) -> Result<(), ChargerError> {
        let power = self.registers.read(REG_STATUS).await;
        let config = self.registers.read(REG_BATFET).await;
        if power < 0 || config < 0 {
            return Err(ChargerError::NoAnswer);
        }
        if power & POWER_GOOD != 0 {
            return Err(ChargerError::UsbConnected);
        }
        pm_hal::logi!(TAG, "Entering shipping mode (power down)");
        // Immediate BATFET cutoff, preserving unrelated timer/reset configuration.
        if self.registers.write(REG_BATFET, config & !0x08 | 0x20).await { Ok(()) } else { Err(ChargerError::NoAnswer) }
    }

    async fn set_advanced_charging_config(&mut self) {
        // Bits 3:0 are the termination current limit. 0000 = 64mA (squeeze maximum charge).
        let reg05 = self.registers.read(REG_PRECHARGE).await;
        if reg05 != -1 {
            self.registers.write(REG_PRECHARGE, reg05 & 0xF0).await;
            pm_hal::logi!(TAG, "Termination current set to 64mA");
        }
        // Bit 0 is the battery recharge threshold. 0 = 100mV.
        let reg06 = self.registers.read(REG_CHARGE_VOLTAGE).await;
        if reg06 != -1 {
            self.registers.write(REG_CHARGE_VOLTAGE, reg06 & !0x01).await;
            pm_hal::logi!(TAG, "Recharge threshold set to VREG-100mV");
        }
    }

    async fn configure(&mut self) -> Result<(), ChargerError> {
        let config = self.config;
        if !self.check_chip().await {
            pm_hal::loge!(TAG, "Failed to initialize SY6970");
            return Err(ChargerError::NoAnswer);
        }
        self.check_chip().await;
        self.set_watchdog_timer(1).await;
        // System power-down voltage 3500 mV, the default. As in XPowersLib, this shifts
        // the whole register by one bit, which turns the 5V boost on (bit 5) ...
        self.registers.update(REG_CONTROL, |v| (v & 0xF1 | ((3500 - 3000) / 100)) << 1).await;
        // ... so turn it off again, then charging on: OTG had disabled it.
        self.registers.clear_bit(REG_CONTROL, 5).await;
        self.registers.set_bit(REG_CONTROL, 4).await;
        // Before the input limit: a detection that starts in between would replace it.
        // On by default in the charger, so it has to be turned off explicitly.
        if config.dpdm_detect {
            self.registers.set_bit(REG_ADC, 0).await;
        } else {
            self.registers.clear_bit(REG_ADC, 0).await;
        }
        self.registers.update(REG_INPUT_LIMIT, |v| v & 0xC0 | ((1500 - 100) / 50)).await;
        // Increased from 4208 to push resting voltage closer to 4.20V
        self.registers.update_unchecked(REG_CHARGE_VOLTAGE, |v| v & 0x03 | ((4224 - 3840) / 16) << 2).await;
        #[allow(clippy::eq_op, reason = "128 mA in steps of 64 mA above 64 mA")]
        self.registers.update_unchecked(REG_PRECHARGE, |v| v & 0x0F | ((128 - 64) / 64) << 4).await;
        self.registers.update_unchecked(REG_CHARGE_CURRENT, |v| v & 0x80 | (CHARGE_CURRENT_MA / 64)).await;
        self.registers.clear_bit(REG_ADC, 3).await; // No high-voltage adapter request (HVDCP).
        self.registers.update_unchecked(REG_ADC, |v| v | 1 << 6 | 1 << 7).await; // Continuous ADC, needed to read voltages.
        self.registers.set_bit(REG_CONTROL, 4).await;

        // Safe IR compensation to NOT trip hardware BATOVP (4.37V limit). Written
        // even when zero, to clear a value left by earlier firmware.
        let _ = self.set_ir_compensation(config.ir_comp_mohm, config.ir_comp_clamp_mv).await;
        self.set_advanced_charging_config().await;
        // Same charge voltage when warm. The sensor is on the board, which is warmer than the battery.
        self.registers.set_bit(REG_BATFET, 4).await;
        self.slow = false;
        self.test_since = None;
        self.next_test = Instant::now().as_millis() + NO_CURRENT_MS;
        pm_hal::logi!(TAG, "SY6970 initialized successfully");
        Ok(())
    }

    pub async fn init(&mut self) -> Result<(), ChargerError> {
        pm_hal::logi!(TAG, "Initializing SY6970 charge driver");
        self.configure().await?;
        pm_hal::logi!(TAG, "SY6970 charge driver initialized successfully");
        Ok(())
    }

    /// Half the current while the board is warm, so that it does not get warmer. Above 60 °C the chip stops by itself.
    async fn slow_down_when_warm(&mut self) {
        let ntc = self.registers.read(REG_ADC_TEMPERATURE).await & 0x7F;
        // No conversion yet, or the read failed.
        if ntc == 0 || ntc == 0x7F {
            return;
        }
        let slow = if self.slow { ntc < COOLED_NTC } else { ntc <= WARM_NTC };
        let current = if slow { CHARGE_CURRENT_MA / 2 } else { CHARGE_CURRENT_MA };
        if slow != self.slow && self.registers.update(REG_CHARGE_CURRENT, |v| v & 0x80 | (current / 64)).await {
            self.slow = slow;
            pm_hal::logi!(TAG, "Charge current: {current} mA");
        }
    }

    async fn look_for_battery(&mut self, state: &RemotePowerState) {
        let now = Instant::now().as_millis();
        let was_missing = self.no_battery;
        if let Some(since) = self.test_since {
            let elapsed = now - since;
            self.no_battery = state.voltage == 0 && (was_missing || elapsed >= TEST_MS);
            if elapsed >= if self.no_battery { RETRY_MS } else { TEST_MS }
                && self.registers.set_bit(REG_CONTROL, 4).await
            {
                self.test_since = None;
                self.next_test = now + if self.no_battery { NO_CURRENT_MS } else { NEXT_TEST_MS };
            }
        } else if state.current > 0 {
            self.no_battery = false;
            self.next_test = self.next_test.max(now + NO_CURRENT_MS);
        } else {
            // Then charging is off, and the voltage is that of the battery.
            let done = state.charge_state == RemoteChargeState::Done;
            if now >= self.next_test && (state.voltage == 0 || !done) && self.registers.clear_bit(REG_CONTROL, 4).await
            {
                self.test_since = Some(now);
            }
        }
        if self.no_battery != was_missing {
            pm_hal::logw!(TAG, "Battery {}", if self.no_battery { "not detected" } else { "detected" });
        }
    }

    pub async fn power_state(&mut self) -> RemotePowerState {
        self.registers.set_bit(REG_CONTROL, 6).await; // Feed the watchdog.
        let mut state = RemotePowerState::EMPTY;
        // A failed read gives 4844 mV, because the -1 is masked too.
        let battery = self.registers.read(REG_BATTERY_VOLTAGE).await & 0x7F;
        state.voltage = if battery == 0 { 0 } else { (battery * 20 + 2304) as u16 };

        const NO_CHARGE: i32 = 0;
        let status = match self.registers.read(REG_STATUS).await {
            -1 => -1,
            value => value >> 3 & 0x03,
        };
        // The register keeps its last value when charging stops.
        let charge_current = if status == NO_CHARGE { 0 } else { self.registers.read(REG_ADC_CURRENT).await };
        state.current = if charge_current > 0 { ((charge_current & 0x7F) * 50) as u16 } else { 0 };
        state.charge_state = match status {
            NO_CHARGE => RemoteChargeState::NotCharging,
            1 | 2 => RemoteChargeState::Charging, // Pre-charge, fast charge
            3 => RemoteChargeState::Done,
            _ => RemoteChargeState::Unknown,
        };

        // PG_STAT is the live input-power status, independent of ADC conversions
        // and DPDM source classification. An OTG output is not a charger input.
        let power_status = self.registers.read(REG_STATUS).await;
        state.is_powered = power_status >= 0 && power_status & POWER_GOOD != 0;
        // Record entry into powered-but-not-charging without requiring a console
        // request or reboot. Do not restart charging or bypass a protection fault.
        if power_status != self.power_status
            && state.is_powered
            && !matches!(state.charge_state, RemoteChargeState::Charging | RemoteChargeState::Done)
        {
            let reg00 = self.registers.read_within(REG_INPUT_LIMIT, 100).await;
            let reg03 = self.registers.read_within(REG_CONTROL, 100).await;
            let reg13 = self.registers.read_within(REG_LIMITS, 100).await;
            pm_hal::logw!(
                TAG,
                "USB powered but not charging: REG00={reg00} REG03={reg03} REG0B={power_status} REG13={reg13} (-1=read failed)"
            );
        }
        // The first read reports latched faults; the second reports current faults.
        // Preserve both: a transient fault may have cleared by the second read.
        let latched = self.registers.read(REG_FAULT).await;
        let current = self.registers.read(REG_FAULT).await;
        let sampled_at = now_ms();
        let f = &mut self.faults;
        (f.latched, f.current, f.sample_ms) = (latched, current, sampled_at);
        if latched > 0 || current > 0 {
            (f.last, f.last_ms) = (if latched > 0 { latched } else { current }, sampled_at);
        }
        state.is_fault = latched > 0 || current > 0;
        if (latched, current) != self.logged_faults {
            pm_hal::logw!(
                TAG,
                "Charger fault registers: latched={latched} current={current} (-1=read failed), charge={}",
                state.charge_state as i32
            );
        }
        self.power_status = power_status;
        self.logged_faults = (latched, current);
        if state.is_powered {
            self.look_for_battery(&state).await;
            self.slow_down_when_warm().await;
            let temperature = if current < 0 { 0 } else { current & 0x07 };
            state.charge_state = match (state.charge_state, temperature) {
                (RemoteChargeState::Charging, _) if self.slow => RemoteChargeState::SlowWarm,
                (RemoteChargeState::NotCharging, HOT) => RemoteChargeState::PausedWarm,
                (RemoteChargeState::NotCharging, COLD) => RemoteChargeState::PausedCold,
                (other, _) => other,
            };
            if self.no_battery {
                (state.voltage, state.current, state.charge_state) = (0, 0, RemoteChargeState::NoBattery);
            }
        } else {
            self.no_battery = false;
            self.next_test = Instant::now().as_millis() + NO_CURRENT_MS;
        }
        // C has a debug log line here with six more register reads. It is not in the
        // firmware: the highest compiled log level is "info".
        state
    }

    /// Reads configuration and status without writes, and without consuming fault
    /// latches. The time limits are short, so that a missing chip cannot add seconds
    /// of delay to routine power management.
    pub async fn diagnostics(&mut self) -> ChargeDiagnostics {
        let sample_ms = now_ms();
        let faults = self.faults;
        let mut registers = [0; 0x15];
        for (register, value) in registers.iter_mut().enumerate() {
            *value = if register == REG_FAULT as usize {
                faults.current as i16
            } else {
                self.registers.read_within(register as u8, 20).await as i16
            };
        }
        ChargeDiagnostics {
            chip: "SY6970",
            registers,
            fault_latched: faults.latched as i16,
            fault_current: faults.current as i16,
            fault_sample_ms: faults.sample_ms,
            sample_ms,
            last_fault: faults.last as i16,
            last_fault_ms: faults.last_ms,
        }
    }

    pub async fn set_watchdog(&mut self, on: bool) {
        self.set_watchdog_timer(on as i32).await;
        pm_hal::logi!(TAG, "SY6970 watchdog {}", if on { "enabled" } else { "disabled" });
    }
    pub async fn deinit(&mut self) {
        // Continuous ADC conversion (enabled in init) keeps converting off the
        // battery through deep sleep, costing tens to hundreds of uA. It gets
        // re-enabled by charge_driver_init on the next boot.
        self.registers.update(REG_ADC, |v| v & !(1 << 7) & !(1 << 6)).await;
        self.set_watchdog_timer(0).await;
        pm_hal::logi!(TAG, "SY6970 deinitialized (ADC + watchdog disabled)");
    }
}
