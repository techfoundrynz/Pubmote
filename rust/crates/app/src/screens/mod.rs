//! One module per screen, as in `firmware/src/screens`.
pub mod about_screen;
pub mod boards_screen;
pub mod charge_screen;
pub mod extras_screen;
mod game_api;
pub mod game_screen;
pub mod games_screen;
pub mod imu_calibration_screen;
pub mod input_calibration_screen;
pub mod menu_screen;
pub mod pairing_screen;
pub mod settings_screen;
pub mod stats_screen;
mod ui_access;
pub mod update_screen;
pub mod wifi_screen;
pub use pm_core::charge_screen_state;
