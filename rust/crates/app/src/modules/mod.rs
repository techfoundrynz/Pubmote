//! `firmware/modules` in the C++ firmware.
pub mod callback_registry;
pub mod charge_estimator;
pub mod comms;
pub mod comms_ble;
pub mod diagnostic_log;
pub mod espnow;
pub mod game_store;
pub mod settings_state;
pub mod settings_store;
pub mod stats;
pub mod update_client;
pub use pm_core::{
    conversion_utils, input_types, json, log_ring, number_utils, protocol, settings_types, telemetry_types, vesc_utils,
};
