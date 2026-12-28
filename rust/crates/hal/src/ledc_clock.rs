//! The clock choice of ESP-IDF's LEDC driver (`LEDC_AUTO_CLK`), shared by both backends.
use crate::EspErr;

/// `ledc_slow_clk_sel_t`. The value is the ID the IDF driver logs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Clock {
    Apb,
    Xtal,
    RcFast,
}
impl Clock {
    /// In the order the IDF driver tries them.
    const ALL: [Clock; 3] = [Clock::Apb, Clock::Xtal, Clock::RcFast];
    fn hz(self) -> u64 {
        match self {
            Clock::Apb => 80_000_000,
            Clock::Xtal => 40_000_000,
            // IDF measures this clock. It is only reached below 39 Hz at 10 bits, which no tone uses.
            Clock::RcFast => 17_500_000,
        }
    }
}

/// The first clock that can make `freq_hz` with a `bits` wide counter, and its divider with 8
/// fractional bits.
pub fn auto_divisor(freq_hz: u32, bits: u8) -> Option<(Clock, u32)> {
    let ticks = freq_hz.wrapping_shl(bits as u32);
    if ticks == 0 {
        return None;
    }
    Clock::ALL.into_iter().find_map(|clock| {
        let div = (((clock.hz() << 8) + (ticks / 2) as u64) / ticks as u64) as u32;
        (256..=0x3FFFF).contains(&div).then_some((clock, div))
    })
}

/// Which clock runs the controller and which timers rely on it. All timers share one clock.
pub struct ClockUse {
    pub clock: Option<Clock>,
    used_by: u8,
}
impl ClockUse {
    pub const fn new() -> Self {
        ClockUse { clock: None, used_by: 0 }
    }
    /// Fails while another timer needs a different clock.
    pub fn claim(&mut self, timer: u8, clock: Clock) -> Result<(), EspErr> {
        if self.clock.is_some_and(|c| c != clock) && self.used_by & !(1 << timer) != 0 {
            return Err(EspErr::FAIL);
        }
        self.used_by |= 1 << timer;
        self.clock = Some(clock);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dividers_match_the_idf_driver() {
        // 80 MHz * 256 / (freq * 2^bits), rounded.
        assert_eq!(auto_divisor(1000, 8), Some((Clock::Apb, 80_000)));
        assert_eq!(auto_divisor(440, 10), Some((Clock::Apb, 45_455)));
        assert_eq!(auto_divisor(77, 10), Some((Clock::Apb, 259_740)));
        assert_eq!(auto_divisor(76, 10), Some((Clock::Xtal, 131_579)));
        assert_eq!(auto_divisor(38, 10).unwrap().0, Clock::RcFast);
        assert_eq!(auto_divisor(1, 10), None);
        assert_eq!(auto_divisor(0, 10), None);
    }
    #[test]
    fn a_running_timer_keeps_the_shared_clock() {
        let mut clocks = ClockUse::new();
        assert_eq!(clocks.claim(1, Clock::Xtal), Ok(()));
        assert_eq!(clocks.claim(1, Clock::Apb), Ok(()));
        assert_eq!(clocks.claim(3, Clock::Apb), Ok(()));
        assert_eq!(clocks.claim(1, Clock::Xtal), Err(EspErr::FAIL));
        assert_eq!(clocks.clock, Some(Clock::Apb));
    }
}
