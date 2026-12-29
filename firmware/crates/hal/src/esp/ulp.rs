//! Runs a program on the ULP FSM coprocessor. The start of the program is in
//! `crate::wake_sampler`, because it runs in the deep-sleep wake stub.
use crate::{
    EspErr, EspResult,
    wake_sampler::{
        Bus, RTC_CNTL_ULP_CP_TIMER_REG, SAMPLER_MAGIC, Sampler, start_after_button_wake, stop_clock, stop_timer,
    },
};
use core::ptr::{addr_of, addr_of_mut};

/// The first words of RTC slow memory: the program and its data. The ULP counts
/// words from the start of this memory.
const WORDS: usize = 128;
const RTC_SLOW_START: usize = 0x5000_0000;
// The linker script puts this section first in RTC slow memory. `arm` checks it.
#[unsafe(link_section = ".rtc_slow.text")]
static mut MEMORY: [u32; WORDS] = [0; WORDS];
/// Written before sleep, read by the wake stub and after the wake.
#[esp_hal::ram(unstable(rtc_slow))]
static mut SAMPLER: Sampler = Sampler::new();

/// Direct register access. Inlined, because the wake stub runs before flash works.
pub(super) struct Registers;
impl Bus for Registers {
    #[inline(always)]
    fn read(&self, address: u32) -> u32 {
        // SAFETY: the callers only use addresses of RTC registers.
        unsafe { (address as *const u32).read_volatile() }
    }
    #[inline(always)]
    fn write(&self, address: u32, value: u32) {
        // SAFETY: as above.
        unsafe { (address as *mut u32).write_volatile(value) }
    }
    #[inline(always)]
    fn delay_us(&self, us: u32) {
        unsafe extern "C" {
            fn ets_delay_us(us: u32);
        }
        // SAFETY: a ROM function without side effects.
        unsafe { ets_delay_us(us) }
    }
}

/// The ROM calls this after a wake from deep sleep, before the bootloader. Only
/// ROM and RTC memory work here, so everything it uses is inlined.
#[unsafe(link_section = ".rtc_fast.text")]
#[inline(never)]
extern "C" fn wake_stub() {
    // SAFETY: nothing else runs yet. Volatile, so no `memcpy` in flash is called.
    unsafe {
        let mut sampler = addr_of!(SAMPLER).read_volatile();
        start_after_button_wake(&Registers, &mut sampler);
        addr_of_mut!(SAMPLER.started).write_volatile(sampler.started);
    }
}
/// Tells the ROM to run the stub at the next wake. The ROM checks a CRC over it.
pub(super) fn install_wake_stub() {
    unsafe extern "C" {
        static _rtc_fast_data_start: u32; // Follows the code in RTC fast memory.
        fn esp_rom_set_rtc_wake_addr(entry: extern "C" fn(), length: usize);
    }
    let length = addr_of!(_rtc_fast_data_start) as usize - wake_stub as *const () as usize;
    // SAFETY: a ROM function that only writes three RTC registers.
    unsafe { esp_rom_set_rtc_wake_addr(wake_stub, length) };
}

fn sampler() -> Sampler {
    // SAFETY: only the power code uses it, from one task at a time.
    unsafe { addr_of!(SAMPLER).read_volatile() }
}
fn set_sampler(value: Sampler) {
    // SAFETY: as above.
    unsafe { addr_of_mut!(SAMPLER).write_volatile(value) }
}

/// Stops the coprocessor and forgets the program for the next wake.
pub fn disarm() {
    set_sampler(Sampler { prepared: 0, started: 0, ..sampler() });
    stop_timer(&Registers);
    stop_clock(&Registers);
}
/// Loads a program that the wake stub starts when `gpio` wakes the chip, and
/// then every `period_us`. `memory` sets data words. The pad pulls must be set.
pub fn arm(gpio: i32, program: &[u32], period_us: u32, memory: &[(usize, u32)]) -> EspResult {
    if addr_of!(MEMORY) as usize != RTC_SLOW_START {
        return Err(EspErr::INVALID_STATE);
    }
    if program.len() > WORDS || !super::gpio::is_rtc(gpio) {
        return Err(EspErr::INVALID_ARG);
    }
    let mut sampler = Sampler::for_pad(&Registers, gpio as u32);
    for (word, code) in program.iter().enumerate() {
        write(word, *code);
    }
    // The period counts cycles of the RTC slow clock.
    let cycles = super::sleep::slow_clock_cycles(period_us);
    let timer_1 = RTC_CNTL_ULP_CP_TIMER_REG + 0x38; // RTC_CNTL_ULP_CP_TIMER_1_REG
    Registers.write(timer_1, Registers.read(timer_1) & 0xFF | cycles << 8);
    for (word, value) in memory {
        write(*word, *value);
    }
    sampler.prepared = SAMPLER_MAGIC;
    set_sampler(sampler);
    Ok(())
}
/// True when the wake stub of this boot started the program.
pub fn started() -> bool {
    sampler().started == SAMPLER_MAGIC
}
/// Stops the timer, waits for a running pass and stops the clock.
pub fn stop() {
    stop_timer(&Registers);
    Registers.delay_us(100); // Let an in-flight instruction retire before stopping its clock.
    stop_clock(&Registers);
}
/// The coprocessor keeps running through a restart, for example when the start after a button wake fails before
/// [`stop`]. The bootloader then writes over the program that it runs.
pub(super) fn stop_leftover() {
    if !started() {
        stop();
    }
}
/// Reads a data word. The ULP only writes the low 16 bits.
pub fn read(word: usize) -> u32 {
    assert!(word < WORDS);
    // SAFETY: in bounds. Volatile, because the ULP writes it too.
    unsafe { addr_of!(MEMORY).cast::<u32>().add(word).read_volatile() }
}
pub fn write(word: usize, value: u32) {
    assert!(word < WORDS);
    // SAFETY: as above.
    unsafe { addr_of_mut!(MEMORY).cast::<u32>().add(word).write_volatile(value) }
}
