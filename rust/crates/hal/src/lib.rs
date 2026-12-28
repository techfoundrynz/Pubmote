//! The one layer that touches hardware.
//!
//! `esp/` is built on `esp-hal`, without ESP-IDF. `host/` is an in-memory fake with the same functions,
//! used by the tests and the simulator. Everything above this crate is safe Rust
//! and compiles for both. Tests drive the fakes through [`fake`].
#![no_std]
#![deny(unsafe_op_in_unsafe_fn)]
extern crate alloc;
#[cfg(not(target_os = "none"))]
extern crate std;

mod err;
pub use err::{Code, EspErr, EspResult};

mod jobs;
mod ticks;
#[macro_use]
mod log_macros;

#[cfg(target_os = "none")]
mod esp;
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

pub use backend::{adc, exec, gpio, heap, i2c, log, nvs, rng, sync, system, task, time, timer, wifi_core};
/// Starts the chip and the scheduler. Only on the device.
#[cfg(target_os = "none")]
pub use esp::boot;

pub mod flash;
pub mod nvs_flash;

/// Wait without a time limit.
pub const FOREVER: u32 = u32::MAX;

/// The four executors. Which work belongs where: see `docs/ARCHITECTURE.md`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Exec {
    /// The vehicle control path. No poll may take longer than 500 us.
    Control,
    /// Services and drivers. No poll may take longer than 5 ms.
    System,
    /// Blocking work: flash and the start of the radio.
    Worker,
    /// Slint and the screens, on the second core.
    Ui,
}
impl Exec {
    pub const COUNT: usize = 4;
    pub const fn name(self) -> &'static core::ffi::CStr {
        match self {
            Exec::Control => c"control",
            Exec::System => c"system",
            Exec::Worker => c"worker",
            Exec::Ui => c"ui",
        }
    }
    pub const fn stack(self) -> u32 {
        match self {
            Exec::Control => 6 * 1024,
            Exec::System => 8 * 1024,
            Exec::Worker => 8 * 1024,
            Exec::Ui => 32 * 1024,
        }
    }
    pub const fn priority(self) -> u32 {
        match self {
            Exec::Control | Exec::Ui => 20,
            Exec::System => 5,
            Exec::Worker => 2,
        }
    }
    pub const fn core(self) -> u32 {
        if matches!(self, Exec::Ui) { 1 } else { 0 }
    }
}

pub mod types {
    //! Types shared by both backends.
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
    /// Heap pools, as in `MALLOC_CAP_*`.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Pool {
        Default,
        Internal,
        /// Internal and DMA-capable.
        InternalDma,
        Psram,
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
