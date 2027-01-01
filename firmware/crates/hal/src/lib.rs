//! The one layer that touches hardware.
//!
//! `esp/` is built on `esp-hal`, without ESP-IDF. `host/` is an in-memory fake with the same functions,
//! used by the tests and the simulator. Everything above this crate is safe Rust
//! and compiles for both. Tests drive the fakes through [`fake`].
#![no_std]
#![cfg_attr(target_os = "none", feature(asm_experimental_arch))]
#![deny(unsafe_op_in_unsafe_fn)]
extern crate alloc;
#[cfg(not(target_os = "none"))]
extern crate std;

pub use err::{Code, EspErr, EspResult};

/// A failure here means the remote cannot work, so it restarts.
#[track_caller]
pub fn check<T>(result: EspResult<T>) -> T {
    result.unwrap_or_else(|error| panic!("ESP_ERROR_CHECK failed: esp_err_t {:#x} ({error})", error.0))
}

#[macro_use]
mod log_macros;
pub mod adc_curve;
pub mod ble;
pub mod bus;
pub mod coredump_format;
mod early_crashes;
mod err;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
#[cfg(target_os = "none")]
mod esp;
pub mod flash;
pub mod host_wait;
mod jobs;
pub mod lcd_types;
mod led_pulses;
mod ledc_clock;
pub mod line_ring;
pub mod nvs_flash;
pub mod poll_time;
pub mod psram_timing;
mod ticks;
pub mod ulp_fsm;
pub mod wake_sampler;
pub mod watchdog_table;
#[cfg(target_os = "none")]
use esp as backend;

#[cfg(not(target_os = "none"))]
mod host;
#[cfg(not(target_os = "none"))]
use host as backend;
/// Controls for the host fakes. Not available on the device.
#[cfg(not(target_os = "none"))]
pub use host::fake;
#[cfg(not(target_os = "none"))]
pub use host::ram_flash::RamFlash;

/// Starts the chip and the scheduler. Only on the device.
#[cfg(target_os = "none")]
pub use esp::boot;

pub use backend::adc;
pub use backend::console;
pub use backend::coredump;
pub use backend::espnow;
pub use backend::exec;
pub use backend::gpio;
pub use backend::heap;
pub use backend::i2c;
pub use backend::idle;
pub use backend::lcd;
pub use backend::led_strip;
pub use backend::log;
pub use backend::nvs;
pub use backend::pwm;
pub use backend::rng;
pub use backend::sleep;
pub use backend::sync;
pub use backend::system;
pub use backend::task;
pub use backend::time;
pub use backend::timer;
pub use backend::ulp;
pub use backend::wifi_core;
pub use backend::wifi_sta;

/// Wait without a time limit.
pub const FOREVER: u32 = u32::MAX;

/// The executors. Which work belongs where: see `docs/architecture.md`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Exec {
    /// The Bluetooth host, above the control path, so that a write leaves at once. Only starts when Bluetooth is
    /// first used.
    Bluetooth,
    /// The vehicle control path. No poll may take longer than 500 us.
    Control,
    /// Services and drivers. No poll may take longer than 5 ms.
    System,
    /// Blocking work: flash and the start of the radio.
    Worker,
    /// Slint and the screens, on the second core.
    Ui,
    /// Sends whole frames to the panel, above `Ui`. It may block for a frame. Only starts on boards with a
    /// framebuffer.
    Display,
}
/// The stack of a thread, in bytes.
#[derive(Clone, Copy, Debug)]
pub struct StackUse {
    pub name: &'static core::ffi::CStr,
    pub size: u32,
    /// Never used so far. Interrupts use the stack of the running thread, so they count too.
    pub unused: u32,
}
/// How many tasks can wait for one executor to start them. More than all permanent tasks, so it does not matter
/// whether an executor gets to run while others spawn.
pub const MAX_STARTING: usize = 32;
impl Exec {
    pub const COUNT: usize = 6;
    pub const ALL: [Exec; Exec::COUNT] =
        [Exec::Bluetooth, Exec::Control, Exec::System, Exec::Worker, Exec::Ui, Exec::Display];
    pub const fn name(self) -> &'static core::ffi::CStr {
        match self {
            Exec::Bluetooth => c"bluetooth",
            Exec::Control => c"control",
            Exec::System => c"system",
            Exec::Worker => c"worker",
            Exec::Ui => c"ui",
            Exec::Display => c"display",
        }
    }
    /// `tools/stack_check.py` checks in each build that the tasks fit. The self-test measures the real use.
    pub const fn stack(self) -> u32 {
        match self {
            Exec::Bluetooth => 10 * 1024,
            Exec::Control => 6 * 1024,
            Exec::System => 12 * 1024,
            Exec::Worker => 10 * 1024,
            Exec::Ui => 32 * 1024,
            Exec::Display => 6 * 1024,
        }
    }
    pub const fn priority(self) -> u32 {
        match self {
            Exec::Bluetooth | Exec::Display => 21,
            Exec::Control | Exec::Ui => 20,
            Exec::System => 5,
            Exec::Worker => 2,
        }
    }
    pub const fn core(self) -> u32 {
        if matches!(self, Exec::Ui | Exec::Display) { 1 } else { 0 }
    }
}

pub mod types {
    //! Types shared by both backends.
    /// Why the chip woke, as bits of `1 << ESP_SLEEP_WAKEUP_*`.
    pub mod wakeup {
        /// Not a wake from deep sleep.
        pub const UNDEFINED: u32 = 1 << 0;
        pub const EXT0: u32 = 1 << 2;
        pub const EXT1: u32 = 1 << 3;
        pub const TIMER: u32 = 1 << 4;
    }
    /// Words in RTC memory that survive deep sleep.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Retained {
        /// Any other reset clears it.
        PowerConnected,
        /// Also survives a restart by software. Anything
        /// after power-on.
        ShippingError,
    }
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
    pub enum Pull {
        #[default]
        None,
        Up,
        Down,
    }
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Mode {
        Disabled,
        Input,
        Output,
        InputOutput,
    }
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
    pub enum Edge {
        #[default]
        None,
        Rising,
        Falling,
        Any,
    }
    /// Where the console and the log go. Fixed per board.
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
    pub enum ConsolePort {
        #[default]
        UsbSerialJtag,
        /// 115200 baud on the default pins.
        Uart0,
    }
    /// Which task crashed and where, from the core dump partition.
    #[derive(Clone, PartialEq, Eq, Debug, Default)]
    pub struct CoredumpSummary {
        pub exc_task: alloc::string::String,
        pub backtrace: alloc::vec::Vec<u32>,
    }
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum AdcUnit {
        One,
        Two,
    }
    /// A value read from or written to NVS. The variant is the stored type.
    #[derive(Clone, PartialEq, Debug)]
    pub enum NvsValue {
        U8(u8),
        I8(i8),
        U16(u16),
        I16(i16),
        U32(u32),
        I32(i32),
        U64(u64),
        I64(i64),
        Str(alloc::string::String),
        Blob(alloc::vec::Vec<u8>),
    }
    /// `nvs_type_t`.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum NvsType {
        U8,
        I8,
        U16,
        I16,
        U32,
        I32,
        U64,
        I64,
        Str,
        Blob,
    }
    /// Heap pools.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Pool {
        Default,
        Internal,
        /// Internal and DMA-capable.
        InternalDma,
        Psram,
    }
    /// The radio drivers. Only one runs at a time. ESP-NOW is part of Wi-Fi.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Radio {
        Wifi,
        Bluetooth,
    }
    /// What a firmware image is checked against. Revisions are major * 100 + minor.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub struct ChipVersion {
        pub revision: u16,
        /// Version of the factory data in the fuses.
        pub block_revision: u16,
        /// Fuses that turn off the check of an image's maximum revisions.
        pub ignore_max_revision: bool,
        pub ignore_max_block_revision: bool,
    }
    /// What the Wi-Fi driver reports on its own.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum StationEvent {
        /// The connection is lost, or a try to connect has failed.
        Disconnected {
            reason: u16,
        },
        ScanDone,
    }
    /// One access point from a scan.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub struct ApRecord {
        /// Ends with a zero.
        pub ssid: [u8; 33],
        pub rssi: i8,
        pub open: bool,
    }
    /// `wifi_country_t`.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub struct WifiCountry {
        pub code: [u8; 2],
        pub first_channel: u8,
        pub channels: u8,
        /// Keep this setting, whatever access points announce.
        pub manual: bool,
    }
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    #[repr(i32)]
    pub enum ResetReason {
        Unknown = 0,
        PowerOn,
        Ext,
        Software,
        Panic,
        IntWdt,
        TaskWdt,
        Wdt,
        DeepSleep,
        Brownout,
        Sdio,
        Usb,
        Jtag,
        Efuse,
        PowerGlitch,
        CpuLockup,
    }
}
pub use types::*;
