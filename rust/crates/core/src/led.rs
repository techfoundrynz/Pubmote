//! The colour of the status LEDs at any time. A port of the animation in `led.c`.
use libm::{cosf, fmaf, pow, round};

/// Time between two frames.
pub const FRAME_MS: u32 = 10;
const BRIGHTNESS_STEP: i32 = 5;
const TRANSITION_US: i64 = 200_000;
/// `float gamma = 2.2` of the C code, used as a double.
const GAMMA: f64 = 2.2f32 as f64;

c_enum! { pub enum LedEffect { None = 0, Pulse = 1, Solid = 2, Rainbow = 3, Charging = 4, } }
c_enum! { pub enum LedChargingState { None = -1, Active = 0, Complete = 1, Powered = 2, } }

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}
impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Rgb { r, g, b }
    }
    /// From 0xRRGGBB.
    pub const fn from_hex(hex: u32) -> Self {
        let [_, r, g, b] = hex.to_be_bytes();
        Rgb { r, g, b }
    }
    fn map2(self, other: Self, f: impl Fn(u8, u8) -> u8) -> Self {
        Rgb { r: f(self.r, other.r), g: f(self.g, other.g), b: f(self.b, other.b) }
    }
}
/// Scales a colour with gamma correction (`adjustBrightness`).
fn adjust_brightness(color: Rgb, scaling: f32) -> Rgb {
    let corrected = pow(scaling as f64, GAMMA) as f32;
    color.map2(color, |c, _| round((c as f32 * corrected) as f64) as u8)
}
/// One gentle breath every two seconds.
fn breath_level(now_us: i64) -> f32 {
    let phase = (now_us % 2_000_000) as f32 / 2_000_000.0;
    // Merged operations as GCC made them.
    fmaf(0.28, fmaf(-0.5, cosf(phase * 6.283_185_5), 0.5), 0.12)
}

pub struct Led {
    effect: LedEffect,
    charging: LedChargingState,
    color: Rgb,
    /// The user's setting.
    max_brightness: u8,
    /// The brightness of the animation now.
    brightness: u8,
    rising: bool,
    hue: i32,
    shown: Rgb,
    transition_from: Rgb,
    transition_start_us: i64,
    /// An alert covers the user's mode.
    alert: bool,
}
impl Led {
    pub const fn new() -> Self {
        Led {
            effect: LedEffect::None,
            charging: LedChargingState::None,
            color: Rgb::new(255, 255, 255),
            max_brightness: 255,
            brightness: 0,
            rising: true,
            hue: 0,
            shown: Rgb::new(0, 0, 0),
            transition_from: Rgb::new(0, 0, 0),
            transition_start_us: 0,
            alert: false,
        }
    }
    fn start_transition(&mut self, now_us: i64) {
        self.transition_from = self.shown;
        self.transition_start_us = now_us;
    }
    pub fn set_solid(&mut self, color: u32, now_us: i64) {
        self.start_transition(now_us);
        self.color = Rgb::from_hex(color);
        self.effect = LedEffect::Solid;
        self.brightness = self.max_brightness;
    }
    pub fn set_pulse(&mut self, color: u32, now_us: i64) {
        self.start_transition(now_us);
        self.color = Rgb::from_hex(color);
        self.effect = LedEffect::Pulse;
        self.brightness = 0;
    }
    pub fn set_rainbow(&mut self, now_us: i64) {
        self.start_transition(now_us);
        self.effect = LedEffect::Rainbow;
        self.brightness = self.max_brightness;
    }
    pub fn set_none(&mut self, now_us: i64) {
        self.start_transition(now_us);
        self.effect = LedEffect::None;
        self.brightness = 0;
    }
    /// Charging colours cover the effect below, which comes back afterwards.
    pub fn set_charging(&mut self, state: LedChargingState, now_us: i64) {
        let old = core::mem::replace(&mut self.charging, state);
        if old != LedChargingState::None && state == LedChargingState::None {
            self.start_transition(now_us);
        }
    }
    pub fn set_brightness(&mut self, brightness: u8, now_us: i64) {
        self.start_transition(now_us);
        self.max_brightness = brightness;
    }
    /// The resting state: the theme colour in "Solid" mode, otherwise dark. Waits for the end of an alert.
    pub fn apply_mode(&mut self, solid: Option<u32>, now_us: i64) {
        match solid {
            _ if self.alert => {}
            Some(color) => self.set_solid(color, now_us),
            None => self.set_none(now_us),
        }
    }
    pub fn set_alert(&mut self, color: u32, now_us: i64) {
        self.alert = true;
        self.set_solid(color, now_us);
    }
    pub fn clear_alert(&mut self, solid: Option<u32>, now_us: i64) {
        if self.alert {
            self.alert = false;
            self.apply_mode(solid, now_us);
        }
    }
    /// The breathing ramp, which turns around at 0 and at the user's brightness.
    fn ramp_brightness(&mut self) {
        let step = if self.rising { BRIGHTNESS_STEP } else { -BRIGHTNESS_STEP };
        let level = self.brightness as i32 + step;
        if level >= self.max_brightness as i32 {
            self.brightness = self.max_brightness;
            self.rising = false;
        } else if level <= 0 {
            self.brightness = 0;
            self.rising = true;
        } else {
            self.brightness = level as u8;
        }
    }
    fn next_rainbow_color(&mut self) {
        self.hue = (self.hue + 1) % 360;
        let sector = self.hue / 60;
        let f = (self.hue as f64 / 60.0 - sector as f64) as f32;
        let (r, g, b) = match sector {
            0 => (1.0, f, 0.0),
            1 => (1.0 - f, 1.0, 0.0),
            2 => (0.0, 1.0, f),
            3 => (0.0, 1.0 - f, 1.0),
            4 => (f, 0.0, 1.0),
            _ => (1.0, 0.0, 1.0 - f),
        };
        self.color = Rgb::new((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8);
    }
    /// The next frame, for all LEDs. Call it every [`FRAME_MS`]. `dark` is the user's "Off" mode, which
    /// also turns off the charging colours.
    pub fn frame(&mut self, now_us: i64, dark: bool) -> Rgb {
        self.shown = if self.charging == LedChargingState::None {
            self.effect_frame(now_us)
        } else {
            self.charging_frame(now_us, dark)
        };
        self.shown
    }
    fn effect_frame(&mut self, now_us: i64) -> Rgb {
        match self.effect {
            LedEffect::Pulse => self.ramp_brightness(),
            LedEffect::Solid => self.brightness = self.max_brightness,
            LedEffect::Rainbow => self.next_rainbow_color(),
            LedEffect::None | LedEffect::Charging => self.brightness = 0,
        }
        let target = adjust_brightness(self.color, (self.brightness as f64 / 255.0) as f32);
        if now_us >= self.transition_start_us + TRANSITION_US {
            return target;
        }
        let progress = ((now_us - self.transition_start_us) as f32 / TRANSITION_US as f32).clamp(0.0, 1.0);
        self.transition_from
            .map2(target, |from, to| fmaf((to as i32 - from as i32) as f32, progress, from as f32) as u8)
    }
    fn charging_frame(&self, now_us: i64, dark: bool) -> Rgb {
        if dark {
            return Rgb::default();
        }
        let (color, level) = match self.charging {
            LedChargingState::Complete => (Rgb::new(32, 255, 64), 0.3),
            LedChargingState::Active => (Rgb::new(255, 96, 0), breath_level(now_us)),
            _ => (Rgb::new(255, 96, 0), 0.2),
        };
        adjust_brightness(color, level * self.max_brightness as f32 / 255.0)
    }
}
impl Default for Led {
    fn default() -> Self {
        Self::new()
    }
}
