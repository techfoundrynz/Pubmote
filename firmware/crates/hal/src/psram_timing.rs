//! When the memory controller samples the data of octal PSRAM at 80 MHz: ESP-IDF's settings and how it chooses
//! one. The right moment differs between boards and chips, so each boot tries all of them.
//! `esp/psram.rs` talks to the hardware.
use core::fmt;

/// A delay of the data lines, and dummy cycles that make the controller read later.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Setting {
    pub din_mode: u8,
    pub din_num: u8,
    pub extra_dummy: u8,
}
const fn setting(din_mode: u8, din_num: u8, extra_dummy: u8) -> Setting {
    Setting { din_mode, din_num, extra_dummy }
}
/// ESP-IDF's table for a core clock of 160 MHz, a memory clock of 80 MHz and data on both clock edges.
pub const SETTINGS: [Setting; 14] = [
    setting(0, 0, 0),
    setting(4, 2, 2),
    setting(2, 1, 2),
    setting(4, 1, 2),
    setting(1, 0, 1),
    setting(4, 0, 2),
    setting(0, 0, 1),
    setting(4, 2, 3),
    setting(2, 1, 3),
    setting(4, 1, 3),
    setting(1, 0, 2),
    setting(4, 0, 3),
    setting(0, 0, 2),
    setting(4, 2, 4),
];
/// The same for a core clock of 240 MHz and a memory clock of 120 MHz.
pub const FAST_SETTINGS: [Setting; 14] = [
    setting(0, 0, 0),
    setting(4, 1, 2),
    setting(1, 0, 1),
    setting(4, 0, 2),
    setting(0, 0, 1),
    setting(4, 1, 3),
    setting(1, 0, 2),
    setting(4, 0, 3),
    setting(0, 0, 2),
    setting(4, 1, 4),
    setting(1, 0, 3),
    setting(4, 0, 4),
    setting(0, 0, 3),
    setting(4, 1, 5),
];
/// The start tries the settings for 120 MHz at 106, 108 .. 150 MHz.
pub const FAST_CLOCKS: usize = 23;
/// Used when the settings that work make no sense.
const DEFAULT: u8 = 5;

/// The result for octal PSRAM.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PsramTuning {
    /// The number of the chosen setting. `None` at 40 MHz, which needs none.
    pub setting: Option<u8>,
    /// The settings that read the test data correctly at 80 MHz, as bits.
    pub good: u16,
    /// The longest row of good settings.
    pub first: u8,
    pub length: u8,
    /// ESP-IDF expects a row of 3 to 5. For any other it takes a default setting.
    pub tuned: bool,
    pub mhz: u8,
}
impl PsramTuning {
    /// Takes the middle of the longest row of settings that work. Bit n of `good` is setting n.
    pub fn choose(good: u16) -> Self {
        let (mut first, mut length, mut row) = (0, 0, 0);
        for n in 0..SETTINGS.len() as u8 {
            row = if good >> n & 1 != 0 { row + 1 } else { 0 };
            if row > length {
                (first, length) = (n + 1 - row, row);
            }
        }
        let end = first + length;
        let best = match length {
            3 | 4 => end - 2,
            5 => end - 3,
            _ => DEFAULT,
        };
        PsramTuning { setting: Some(best), good, first, length, tuned: matches!(length, 3..=5), mhz: 80 }
    }
}
/// A setting for 120 MHz, and how much colder and warmer the chip may get with it, in °C.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FastTuning {
    pub setting: u8,
    pub colder: i8,
    pub warmer: i8,
}
impl FastTuning {
    /// Takes the setting with the most reserve on both sides. Bit n of `good[c]` is setting n at `106 + 2 * c` MHz.
    ///
    /// ESP-IDF's numbers: the setting must work from 112 to 128 MHz at every temperature, and 5 °C more move the
    /// clocks at which it works down by 1 MHz.
    pub fn choose(good: &[u16; FAST_CLOCKS]) -> Option<Self> {
        const ENOUGH: i8 = 20;
        let mhz = |clock: usize| 106 + 2 * clock as i32;
        let works = |clock: &usize, setting: u8| good[*clock] >> setting & 1 != 0;
        let tuning = |setting| {
            let middle = 7; // 120 MHz
            let lowest = (0..=middle).rev().take_while(|c| works(c, setting)).last()?;
            let highest = (middle..FAST_CLOCKS).take_while(|c| works(c, setting)).last()?;
            let (colder, warmer) = ((112 - mhz(lowest)) * 5, (mhz(highest) - 128) * 5);
            Some(FastTuning { setting, colder: colder as i8, warmer: warmer as i8 })
        };
        let reserve = |t: &FastTuning| t.colder.min(t.warmer);
        // The first of equal ones, which waits for fewer cycles.
        let best = (0..FAST_SETTINGS.len() as u8).filter_map(tuning).rev().max_by_key(reserve)?;
        (reserve(&best) >= ENOUGH).then_some(best)
    }
}
impl fmt::Display for PsramTuning {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} MHz, ", self.mhz)?;
        if let (120, Some(setting)) = (self.mhz, self.setting) {
            // Chosen by its reserve, see `FastTuning`.
            return write!(f, "setting {setting}");
        }
        if let Some(setting) = self.setting {
            write!(f, "{} setting {setting}, ", if self.tuned { "tuned" } else { "default" })?;
        }
        match self.length {
            0 => write!(f, "none works"),
            _ => write!(f, "{} to {} work", self.first, self.first + self.length - 1),
        }?;
        write!(f, " ({:#06x})", self.good)
    }
}
