#[derive(Clone, Copy, PartialEq, Debug)]
pub struct HsvColor { pub h: f32, pub s: f32, pub v: f32 }
pub fn rgb_to_hsv(_rgb: u32) -> HsvColor { todo!() }
pub fn hsv_to_rgb(_h: f32, _s: f32, _v: f32) -> u32 { todo!() }
pub fn generate_color_slider_track(_w: f32, _h: f32, _mode: i32, _hue: f32, _sat: f32, _lit: f32) -> pm_ui::slint::Image { todo!() }
