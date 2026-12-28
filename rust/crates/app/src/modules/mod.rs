//! `firmware/modules` in the C++ firmware.
pub mod callback_registry;
pub mod charge_estimator;
pub mod comms;
pub mod comms_ble;
pub mod conversion_utils;
pub mod diagnostic_log;
pub mod espnow;
pub mod game_store;
pub use pm_core::{json, log_ring};
pub mod number_utils;
pub mod settings_state;
pub mod settings_store;
pub mod settings_types;
pub mod stats;
pub mod update_client;
pub use pm_core::{input_types, json, log_ring, protocol, telemetry_types, vesc_utils};
