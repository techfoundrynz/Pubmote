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

mod err;
pub use err::{Code, EspErr, EspResult};
pub mod adc_curve;
pub mod coredump_format;
pub mod line_ring;
pub mod watchdog_table;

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

pub use backend::{adc, gpio, heap, i2c, log, nvs, sync, system, task, time, timer, wifi_core};
/// Starts the chip and the scheduler. Only on the device.
#[cfg(target_os = "none")]
pub use esp::boot;

/// Wait without a time limit.
pub const FOREVER: u32 = u32::MAX;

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
    /// Heap pools, as in `MALLOC_CAP_*`.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Pool {
        Default,
        Internal,
        /// Internal and DMA-capable.
        InternalDma,
        Psram,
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
