//! Formats on flash, byte-compatible with ESP-IDF: LittleFS and the file system of the remote, image check and
//! core dump.
//!
//! NVS, the partition table and the OTA selection are in `pm-hal` (`nvs_flash`, `flash`), because the radio
//! driver there keeps its calibration in NVS.
#![no_std]
#![forbid(unsafe_code)]
extern crate alloc;

pub mod fs;
pub mod game_store;
pub mod image;
pub mod littlefs;
pub mod ota;
