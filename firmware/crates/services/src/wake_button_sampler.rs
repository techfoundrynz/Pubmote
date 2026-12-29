//! Checks the 500 ms power-on hold with the ULP coprocessor, which samples the
//! button while the main CPU boots.
//!
//! `wake_button_sampler_prepare` loads the program before sleep. The wake stub
//! in `pm_hal::ulp` starts it when the button wakes the chip, long before this
//! firmware runs.
use pm_board::POWER_ON_HOLD_MS;
use pm_hal::{
    EspErr, EspResult, exec,
    task::Wdt,
    time, ulp,
    ulp_fsm::{R0, R3, RTC_GPIO_IN_NEXT_S, RTC_GPIO_IN_REG, addi, bl, bx, end, halt, ld, movi, rd_reg, st, subi},
};

const TAG: &core::ffi::CStr = c"PUBREMOTE-WAKE";

pm_core::c_enum! { pub enum WakeButtonSample { Unavailable = 0, Pending = 1, Confirmed = 2, Cancelled = 3, } }

const SAMPLE_PERIOD_US: u32 = 10000;
const SAMPLE_COUNT: u32 = POWER_ON_HOLD_MS / 10;
const _: () = assert!(POWER_ON_HOLD_MS.is_multiple_of(10), "Wake hold must use whole 10 ms samples");
/// Words of the ULP memory, behind the program.
const RESULT_WORD: usize = 126;
const COUNT_WORD: usize = 127;

/// Samples until release or a confirmed hold, then stops the ULP timer. One
/// pass per sample. Branch targets are words: `bl` relative, `bx` absolute.
pub const fn wake_button_program(gpio: u32, active_level: u32) -> [u32; 15] {
    let pin = gpio + RTC_GPIO_IN_NEXT_S;
    [
        rd_reg(RTC_GPIO_IN_REG, pin, pin),
        subi(R0, R0, active_level),
        bl(3, 1), // Pressed: count it.
        movi(R0, WakeButtonSample::Cancelled as u32),
        bx(11),
        movi(R3, COUNT_WORD as u32),
        ld(R0, R3, 0),
        addi(R0, R0, 1),
        st(R0, R3, 0),
        bl(5, SAMPLE_COUNT), // Not long enough yet: wait for the next pass.
        movi(R0, WakeButtonSample::Confirmed as u32),
        movi(R3, RESULT_WORD as u32),
        st(R0, R3, 0),
        end(),
        halt(),
    ]
}

/// Load before sleep; the coprocessor stays stopped until a button wake.
pub fn wake_button_sampler_prepare(gpio: i32, active_level: i32) -> EspResult {
    ulp::disarm();
    if gpio < 0 {
        return Ok(());
    }
    if gpio > 21 || !(0..=1).contains(&active_level) {
        return Err(EspErr::INVALID_ARG);
    }
    let program = wake_button_program(gpio as u32, active_level as u32);
    let memory = [(RESULT_WORD, WakeButtonSample::Pending as u32), (COUNT_WORD, 0)];
    ulp::arm(gpio, &program, SAMPLE_PERIOD_US, &memory)
}

pub fn wake_button_sampler_result() -> WakeButtonSample {
    if !ulp::started() {
        return WakeButtonSample::Unavailable;
    }
    // The ULP writes its program counter into the high half.
    match ulp::read(RESULT_WORD) & 0xffff {
        1 => WakeButtonSample::Pending,
        2 => WakeButtonSample::Confirmed,
        _ => WakeButtonSample::Cancelled,
    }
}

/// Keeps RTC input ownership until sampling finishes, before digital GPIO init.
/// For early boot: it blocks the calling thread.
pub fn wake_button_sampler_finish(wdt: &Wdt) {
    if !ulp::started() {
        return;
    }
    let deadline = time::now_us() + POWER_ON_HOLD_MS as i64 * 1000 + 100_000;
    while wake_button_sampler_result() == WakeButtonSample::Pending && time::now_us() < deadline {
        wdt.feed();
        exec::block_on(time::delay_ticks(5));
    }
    ulp::stop();
    if wake_button_sampler_result() == WakeButtonSample::Pending {
        ulp::write(RESULT_WORD, WakeButtonSample::Cancelled as u32);
    }
    let (result, samples) = (wake_button_sampler_result() as u32, ulp::read(COUNT_WORD) & 0xffff);
    pm_hal::logi!(TAG, "ULP hold result={result} samples={samples}");
}
