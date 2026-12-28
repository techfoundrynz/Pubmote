//! Implemented by `crate::display::slint_display`.
use crate::modules::settings_types::ScreenRotation;
pub fn display_get_frame_count() -> u32 { todo!() }
/// Begins panel setup without starting UI tasks; `display_init` joins it.
pub fn display_prepare() { todo!() }
pub fn display_init() { todo!() }
pub fn display_deinit() { todo!() }
pub fn display_get_bl_level() -> u8 { todo!() }
pub fn display_set_bl_level(_level: u8) { todo!() }
pub fn display_set_rotation(_rotation: ScreenRotation) { todo!() }
pub fn display_off() { todo!() }
pub fn display_get_hbm() -> bool { todo!() }
pub fn display_set_hbm(_active: bool) { todo!() }
pub fn display_supports_hbm() -> bool { todo!() }
