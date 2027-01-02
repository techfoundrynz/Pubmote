//! Everything that runs in the background: power and charging, sleep timer, LED, buzzer, haptics, IMU, console,
//! diagnostics and the hand-over of the radio. Knows nothing about the UI.
#![no_std]
#![deny(unsafe_op_in_unsafe_fn)]
extern crate alloc;
#[cfg(not(target_os = "none"))]
extern crate std;

mod board_alarm;
pub mod buzzer;
pub mod callback_registry;
pub mod charge;
mod connection_alerts;
pub mod console;
pub mod diagnostic_log;
pub mod game_store;
pub mod haptic;
pub mod i2c;
pub mod imu;
pub mod led;
pub mod mem_debug;
pub mod powermanagement;
pub mod preferences;
pub mod radio_session;
pub mod restart;
pub mod settings_console;
pub mod sleep_timer;
pub mod startup;
pub mod vehicle_state;
pub mod wake_button_sampler;
