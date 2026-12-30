//! Wi-Fi station, IP, TLS, HTTP and the firmware update. Knows nothing about the
//! screens and the control path: callers send commands and get results.
#![no_std]
#![deny(unsafe_op_in_unsafe_fn)]
extern crate alloc;
#[cfg(not(target_os = "none"))]
extern crate std;

pub mod http;
pub mod ip;
pub mod pets;
pub mod stream;
pub mod tls;
pub mod update;
pub mod wifi;
