//! The signal for WS2812 LEDs, as the encoder of Espressif's `led_strip` makes it.

/// 0.1 us for each tick.
pub const TICK_HZ: u32 = 10_000_000;
/// The largest strip on our boards has 4.
pub const MAX_LEDS: usize = 4;
/// 24 bits for each LED, and the pause after which the LEDs take the colours over.
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
pub const MAX_PULSES: usize = MAX_LEDS * 24 + 1;

/// A level, and then low.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Pulse {
    pub first: bool,
    pub first_ticks: u16,
    pub low_ticks: u16,
}
const ZERO: Pulse = Pulse { first: true, first_ticks: 3, low_ticks: 9 };
const ONE: Pulse = Pulse { first: true, first_ticks: 9, low_ticks: 3 };
/// 280 us.
const RESET: Pulse = Pulse { first: false, first_ticks: 1400, low_ticks: 1400 };

/// The highest bit of each byte goes first.
pub fn pulses(grb: &[[u8; 3]]) -> impl Iterator<Item = Pulse> {
    let bits = grb.iter().flatten().flat_map(|byte| (0..8).rev().map(move |bit| byte >> bit & 1 != 0));
    bits.map(|bit| if bit { ONE } else { ZERO }).chain([RESET])
}
