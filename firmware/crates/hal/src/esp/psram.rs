//! Starts PSRAM. `esp-hal` does most of it, but leaves out two steps of ESP-IDF, which decide whether octal PSRAM
//! works at 80 MHz: it does not look for the right moment to sample the data, and it does not test the memory.
use super::{
    cache::{flush, without_caches},
    chip_temperature,
    sync::{Critical, IPC},
    system,
    timer::Timer,
};
use crate::{
    ResetReason,
    psram_timing::{FAST_CLOCKS, FAST_SETTINGS, FastTuning, PsramTuning, SETTINGS, Setting},
};
use core::{
    ptr::{self, null, null_mut},
    sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed},
};
use esp_hal::{
    peripherals::{CPU_CTRL, PSRAM},
    psram::{Psram, PsramConfig, PsramMode},
    system::CpuControl,
};

const TAG: &core::ffi::CStr = c"esp_psram";

static TUNING: Critical<Option<PsramTuning>> = Critical::new(None);
/// How octal PSRAM reads its data. `None` for quad PSRAM.
pub fn psram_tuning() -> Option<PsramTuning> {
    TUNING.get()
}

/// PSRAM that never answers stops the CPU, and the watchdog restarts the chip. This mark tells the next start.
#[esp_hal::ram(unstable(rtc_slow, persistent))]
static mut FAST_TEST: u32 = 0;
/// Any number that memory does not hold by chance after power-on.
const FAST_TEST_RUNS: u32 = 0x5EED_0080;
/// The same for the test at 120 MHz.
const FASTEST_TEST_RUNS: u32 = 0x5EED_0120;

/// Returns the address and the size of PSRAM, or a size of 0 if it does not work. Only while one core runs.
pub(super) fn start(peripheral: PSRAM<'static>, octal: bool, mhz: u8) -> (*mut u8, usize) {
    let mode = if octal { PsramMode::OctalSpi } else { PsramMode::QuadSpi };
    let psram = Psram::new(peripheral, PsramConfig { mode, ..Default::default() });
    let (start, size) = psram.raw_parts();
    core::mem::forget(psram);
    if size == 0 {
        crate::loge!(TAG, "PSRAM chip is not connected, or wrong PSRAM line mode");
        if octal {
            // `esp-hal` stopped in the middle: flash at 20 MHz, and registers set up for commands to PSRAM.
            // SAFETY: nothing uses PSRAM, and `apply` is in RAM.
            IPC.lock(|| unsafe {
                apply(&HALF_SPEED, NO_DELAY);
                change(SPI1 + DDR, FMEM_VAR_DUMMY, 0);
            });
        }
        return (start, 0);
    }
    // SAFETY: an aligned word in RTC memory, which only this function uses. The same for the write.
    let last = unsafe { (&raw const FAST_TEST).read_volatile() };
    let stopped = last == FAST_TEST_RUNS;
    let mark = |value| unsafe { (&raw mut FAST_TEST).write_volatile(value) };
    let mut works = false;
    if octal {
        let vendor = VENDOR.load(Relaxed);
        let name = match vendor {
            VENDOR_AP => "AP",
            VENDOR_UNILC => "UnilC",
            _ => "UNKNOWN",
        };
        crate::logi!(TAG, "vendor id    : {vendor:#04x} ({name})");
    }
    if octal && stopped {
        crate::loge!(TAG, "The last start stopped in the test of PSRAM");
    } else if octal {
        mark(FAST_TEST_RUNS);
        // SAFETY: PSRAM works, nothing uses it yet, and `measure` and `apply` are in RAM.
        let tuning = IPC.lock(|| unsafe {
            let tuning = PsramTuning::choose(measure());
            apply(&HIGH_SPEED, ram_setting(tuning.setting));
            tuning
        });
        TUNING.set(Some(tuning));
        match tuning.tuned {
            true => crate::logi!(TAG, "PSRAM {tuning}"),
            false => crate::logw!(TAG, "PSRAM tuning fail: {tuning}"),
        }
    }
    if octal && !stopped && mhz == 120 {
        if last == FASTEST_TEST_RUNS || crashed() {
            crate::logw!(TAG, "The last run crashed, so no 120 MHz this time");
            // SAFETY: only this function uses it.
            unsafe { (&raw mut SAVED).write_volatile([0; 2]) };
        } else {
            mark(FASTEST_TEST_RUNS);
            // SAFETY: nothing uses this memory yet, and only one core runs.
            works = unsafe { start_fast() && test(start, size) };
            if !works {
                go_to_80_mhz();
            }
            mark(FAST_TEST_RUNS);
        }
    }
    if !works && !(octal && stopped) {
        // SAFETY: nothing uses this memory yet.
        works = unsafe { test(start, size) };
    }
    // So the start after a slow one tries the full speed again.
    mark(0);
    if octal && !works {
        crate::loge!(TAG, "PSRAM does not work at 80 MHz, using 40 MHz");
        // SAFETY: as above.
        IPC.lock(|| unsafe { apply(&HALF_SPEED, NO_DELAY) });
        TUNING.set(Some(PsramTuning { setting: None, mhz: 40, ..TUNING.get().unwrap_or(PsramTuning::choose(0)) }));
        // SAFETY: as above.
        works = unsafe { test(start, size) };
    }
    if !works {
        crate::loge!(TAG, "External RAM failed memory test!");
    }
    (start, if works { size } else { 0 })
}

/// A wrong read at 120 MHz can look like any other crash.
fn crashed() -> bool {
    use ResetReason::*;
    matches!(system::reset_reason(), Panic | IntWdt | TaskWdt | Wdt | CpuLockup)
}
/// The setting for 120 MHz and the temperatures of the chip in °C it is good for. The second word is the first one
/// inverted. The remote keeps it while it is off, so most starts need no new measurement.
#[esp_hal::ram(unstable(rtc_slow, persistent))]
static mut SAVED: [u32; 2] = [0; 2];
fn saved() -> Option<(u8, i8, i8)> {
    // SAFETY: only `start` uses it.
    let [value, inverted] = unsafe { (&raw const SAVED).read_volatile() };
    let [setting, coldest, warmest, _] = value.to_le_bytes();
    (value == !inverted && (setting as usize) < FAST_SETTINGS.len()).then_some((setting, coldest as i8, warmest as i8))
}
/// What [`follow_temperature`] needs: the setting for 80 MHz and the temperatures in °C that 120 MHz is good for.
static FAST: Critical<Option<(PsramTuning, i8, i8)>> = Critical::new(None);

/// Goes to 120 MHz if a setting works with enough reserve for other temperatures.
///
/// # Safety
/// Nothing may use PSRAM, and the other core must not run.
unsafe fn start_fast() -> bool {
    chip_temperature::start();
    let (Some(slow), Some(now)) = (TUNING.get(), chip_temperature::measure()) else { return false };
    let known =
        saved().filter(|(_, coldest, warmest)| (coldest.saturating_add(10)..warmest.saturating_sub(10)).contains(&now));
    let (setting, coldest, warmest) = match known {
        Some(known) => known,
        None => {
            // SAFETY: promised by the caller. `measure_fast` and `apply` are in RAM.
            let good = IPC.lock(|| unsafe {
                let good = measure_fast();
                apply(&HIGH_SPEED, ram_setting(slow.setting));
                good
            });
            let Some(tuning) = FastTuning::choose(&good) else {
                crate::logw!(TAG, "No setting for 120 MHz has enough reserve");
                return false;
            };
            let new = (tuning.setting, now.saturating_sub(tuning.colder), now.saturating_add(tuning.warmer));
            let value = u32::from_le_bytes([new.0, new.1 as u8, new.2 as u8, 0]);
            // SAFETY: only `start` uses it.
            unsafe { (&raw mut SAVED).write_volatile([value, !value]) };
            new
        }
    };
    // SAFETY: promised by the caller. The settings are in RAM.
    IPC.lock(|| unsafe { apply(&FAST_SPEED, RAM_FAST_SETTINGS[setting as usize]) });
    let tuning = PsramTuning { setting: Some(setting), mhz: 120, ..slow };
    TUNING.set(Some(tuning));
    FAST.set(Some((slow, coldest, warmest)));
    crate::logi!(TAG, "PSRAM {tuning}, good from {coldest} to {warmest} °C, now {now} °C");
    true
}
/// Only while the other core does not run.
fn go_to_80_mhz() {
    if let Some((slow, ..)) = FAST.with(Option::take) {
        // SAFETY: promised by the caller. `apply` is in RAM.
        IPC.lock(|| unsafe { apply(&HIGH_SPEED, ram_setting(slow.setting)) });
        TUNING.set(Some(slow));
    }
}
/// Goes back to 80 MHz before the chip gets too warm or too cold for the setting. Call it after the start.
pub(super) fn follow_temperature() {
    if FAST.get().is_none() {
        return;
    }
    // The PHY library uses the sensor too, so a single odd value does not count, nor a few missing ones.
    static ODD: AtomicU8 = AtomicU8::new(0);
    const TOO_ODD: u8 = 10;
    let check = || {
        let Some((_, coldest, warmest)) = FAST.get() else { return };
        let now = chip_temperature::measure();
        let odd = match now {
            Some(now) if (coldest..=warmest).contains(&now) => 0,
            Some(_) => ODD.load(Relaxed) + TOO_ODD / 2,
            None => ODD.load(Relaxed) + 1,
        };
        ODD.store(odd, Relaxed);
        if odd >= TOO_ODD {
            // SAFETY: core 1 only gets stopped for a moment, and nothing else uses this driver now.
            let cores = CpuControl::new(unsafe { CPU_CTRL::steal() });
            let stopped = cores.park_other_core();
            go_to_80_mhz();
            drop(stopped);
            crate::logw!(TAG, "PSRAM goes back to 80 MHz at {now:?} °C");
        }
    };
    match Timer::new(c"psram", check) {
        Ok(timer) => {
            timer.start_now(1_000_000);
            core::mem::forget(timer);
        }
        Err(_) => go_to_80_mhz(),
    }
}

/// Slows flash and PSRAM down to 20 MHz. Then both work at any CPU clock. The delays for 80 MHz only fit the
/// clock they were chosen for, and the CPU clock also changes the one of the memory.
///
/// # Safety
/// Interrupts must be off, and the other core must not run.
pub(super) unsafe fn slow_down() {
    // SAFETY: promised by the caller. `apply` is in RAM.
    unsafe { apply(&LOW_SPEED, NO_DELAY) }
}

/// Writes one word in every 32 bytes, then reads them all.
///
/// # Safety
/// The memory must be mapped and unused.
unsafe fn test(start: *mut u8, size: usize) -> bool {
    let words = start.cast::<u32>();
    let samples = || (0..size / 4).step_by(8);
    let pattern = |n: usize| n as u32 ^ 0xAAAA_AAAA;
    for n in samples() {
        // SAFETY: inside the memory.
        unsafe { words.add(n).write_volatile(pattern(n)) };
    }
    // Otherwise the last 32 KB would come from the cache.
    flush();
    // SAFETY: as above.
    let mut wrong = samples().filter(|n| unsafe { words.add(*n).read_volatile() } != pattern(*n));
    let Some(first) = wrong.next() else {
        crate::logi!(TAG, "SPI SRAM memory test OK");
        return true;
    };
    let count = 1 + wrong.count();
    let address = start as usize + first * 4;
    crate::loge!(TAG, "SPI SRAM memory test fail. {count}/{} writes failed, first @ {address:X}", size / 32);
    false
}

/// The same memory controller has two register blocks: number 0 serves the caches, number 1 sends single
/// commands. Both share the clock and the delays of block 0.
const SPI0: usize = 0x6000_3000;
const SPI1: usize = 0x6000_2000;
const CLOCK: usize = 0x14;
const CACHE_FCTRL: usize = 0x3C;
const SRAM_CLK: usize = 0x50;
const W0: usize = 0x58;
const SMEM_TIMING_CALI: usize = 0xBC;
const SMEM_DIN_MODE: usize = 0xC0;
const SMEM_DIN_NUM: usize = 0xC4;
const DDR: usize = 0xE0;
const CORE_CLK_SEL: usize = 0xEC;

const CACHE_USR_CMD_4BYTE: u32 = 1 << 1;
const FMEM_VAR_DUMMY: u32 = 1 << 1;
const TIMING_CLK_ENA: u32 = 1 << 0;
const TIMING_CALI: u32 = 1 << 1;
const EXTRA_DUMMY_S: u32 = 2;

// The functions below run with the caches off. So they use no library functions and no constants from flash, and
// `while` instead of iterators, whose functions could end up in flash.
#[inline(always)]
unsafe fn read(register: usize) -> u32 {
    // SAFETY: the caller passes a register of the memory controller.
    unsafe { ptr::with_exposed_provenance::<u32>(register).read_volatile() }
}
#[inline(always)]
unsafe fn write(register: usize, value: u32) {
    // SAFETY: as above.
    unsafe { ptr::with_exposed_provenance_mut::<u32>(register).write_volatile(value) }
}
/// Changes the bits of `mask`.
#[inline(always)]
unsafe fn change(register: usize, mask: u32, value: u32) {
    // SAFETY: as above.
    unsafe { write(register, read(register) & !mask | value) }
}

/// Register values for a speed of the memory controller.
struct Speed {
    core: u32,
    flash: u32,
    psram: u32,
}
const CORE_80_MHZ: u32 = 0;
const CORE_160_MHZ: u32 = 2;
const CORE_240_MHZ: u32 = 3;
/// The clock registers for a clock of the core divided by `n`, an even number, 1 or 3.
const fn divided_by(n: u32) -> u32 {
    if n == 1 { 1 << 31 } else { (n - 1) << 16 | (n / 2 - 1) << 8 | (n - 1) }
}
/// Flash and PSRAM at 20 MHz, which works without any delay.
#[esp_hal::ram]
static LOW_SPEED: Speed = Speed { core: CORE_80_MHZ, flash: divided_by(4), psram: divided_by(4) };
/// Both at 80 MHz.
#[esp_hal::ram]
static HIGH_SPEED: Speed = Speed { core: CORE_160_MHZ, flash: divided_by(2), psram: divided_by(2) };
/// Flash at 80 MHz and PSRAM at 120 MHz.
#[esp_hal::ram]
static FAST_SPEED: Speed = Speed { core: CORE_240_MHZ, flash: divided_by(3), psram: divided_by(2) };
/// Flash at 80 MHz and PSRAM at 40 MHz, which needs no tuning in ESP-IDF.
#[esp_hal::ram]
static HALF_SPEED: Speed = Speed { core: CORE_80_MHZ, flash: divided_by(1), psram: divided_by(2) };
#[esp_hal::ram]
static RAM_SETTINGS: [Setting; SETTINGS.len()] = SETTINGS;
#[esp_hal::ram]
static RAM_FAST_SETTINGS: [Setting; FAST_SETTINGS.len()] = FAST_SETTINGS;
const NO_DELAY: Setting = Setting { din_mode: 0, din_num: 0, extra_dummy: 0 };

fn ram_setting(number: Option<u8>) -> Setting {
    number.map_or(NO_DELAY, |n| RAM_SETTINGS[n as usize])
}

/// Sets the clocks of flash and PSRAM.
#[inline(always)]
unsafe fn set_speed(speed: &Speed) {
    // SAFETY: valid registers and values.
    unsafe {
        change(SPI0 + CORE_CLK_SEL, 3, speed.core);
        write(SPI0 + CLOCK, speed.flash);
        write(SPI1 + CLOCK, speed.flash);
        write(SPI0 + SRAM_CLK, speed.psram);
    }
}
/// The delay of all 8 data lines and the strobe.
#[inline(always)]
unsafe fn set_delay(setting: Setting) {
    const EACH_3_BITS: u32 = 0o111_111_111;
    const EACH_2_BITS: u32 = 0x1_5555;
    // SAFETY: valid registers and values.
    unsafe {
        change(SPI0 + SMEM_DIN_MODE, EACH_3_BITS * 7, EACH_3_BITS * setting.din_mode as u32);
        change(SPI0 + SMEM_DIN_NUM, EACH_2_BITS * 3, EACH_2_BITS * setting.din_num as u32);
    }
}
/// For reads through the cache. Single commands count their dummy cycles themselves.
#[inline(always)]
unsafe fn set_extra_dummy(cycles: u8) {
    let value = if cycles == 0 { 0 } else { TIMING_CALI | (cycles as u32) << EXTRA_DUMMY_S };
    // SAFETY: as above.
    unsafe { change(SPI0 + SMEM_TIMING_CALI, TIMING_CALI | 7 << EXTRA_DUMMY_S, value) };
}

/// Goes to the full speed, with this setting for PSRAM.
///
/// # Safety
/// Interrupts must be off, and the other core must not run.
#[esp_hal::ram]
unsafe fn apply(speed: &Speed, setting: Setting) {
    // SAFETY: promised by the caller. `speed` is in RAM.
    unsafe {
        without_caches(|| {
            set_speed(speed);
            set_delay(setting);
            set_extra_dummy(setting.extra_dummy);
        });
    }
}

/// `esp_rom_spiflash_legacy_data_t`, up to what is used here.
#[repr(C)]
struct RomFlashData {
    chip: [u32; 6],
    /// Dummy cycles that the ROM adds to each command, for register block 0 and 1.
    dummy_len_plus: [u8; 2],
}
unsafe extern "C" {
    static rom_spiflash_legacy_data: *mut RomFlashData;
    /// The function in ROM. Without `__real_` it is the one below, see `build.rs` of the firmware.
    #[link_name = "__real_esp_rom_opiflash_exec_cmd"]
    fn rom_command(
        block: i32,
        mode: u32,
        command: u32,
        command_bits: i32,
        address: u32,
        address_bits: i32,
        dummy_bits: i32,
        send: *const u32,
        send_bits: i32,
        receive: *mut u32,
        receive_bits: i32,
        chip_selects: u32,
        is_write_erase: bool,
    );
}
/// Words in one command. The controller has a buffer of 64 bytes, and ESP-IDF uses half of it.
const PART: usize = 8;
const PARTS: usize = 2;
const TEST_WORD: u32 = 0xa5ff_005a;

const OPI_DTR_MODE: u32 = 7;
const PSRAM_CHIP: u32 = 1 << 1;
const SYNC_READ: u32 = 0x0000;
const SYNC_WRITE: u32 = 0x8080;
const READ_DUMMY: i32 = 2 * (10 - 1);
const WRITE_DUMMY: i32 = 2 * (5 - 1);
const REGISTER_DUMMY: i32 = 2 * (5 - 1);

#[inline(always)]
unsafe fn command(command: u32, part: usize, dummy: i32, send: *const u32, receive: *mut u32) {
    const BITS: i32 = PART as i32 * 32;
    let bits = |data: bool| if data { BITS } else { 0 };
    // SAFETY: the caller passes pointers to `PART` words, or null.
    unsafe {
        rom_command(
            1,
            OPI_DTR_MODE,
            command,
            16,
            (part * PART * 4) as u32,
            32,
            dummy,
            send,
            bits(!send.is_null()),
            receive,
            bits(!receive.is_null()),
            PSRAM_CHIP,
            false,
        );
    }
}

const VENDOR_AP: u8 = 0x0D;
const VENDOR_UNILC: u8 = 0x1A;
const VENDOR_BITS: u8 = 0x1F;
/// What the chip says. `NO_CHIP` if it does not keep data.
static VENDOR: AtomicU8 = AtomicU8::new(NO_CHIP);
const NO_CHIP: u8 = 0xFF;

/// The linker gives this function the commands that `esp-hal` sends to PSRAM. `esp-hal` only accepts chips from AP.
/// ESP-IDF accepts any chip that keeps data, for example those from UnilC. So this does ESP-IDF's
/// check, and tells `esp-hal` that a good chip is from AP. It treats all the same otherwise, as ESP-IDF does.
///
/// # Safety
/// As for the function in ROM.
#[unsafe(no_mangle)]
#[esp_hal::ram]
unsafe extern "C" fn __wrap_esp_rom_opiflash_exec_cmd(
    block: i32,
    mode: u32,
    command_word: u32,
    command_bits: i32,
    address: u32,
    address_bits: i32,
    dummy_bits: i32,
    send: *const u32,
    send_bits: i32,
    receive: *mut u32,
    receive_bits: i32,
    chip_selects: u32,
    is_write_erase: bool,
) {
    const REGISTER_READ: u32 = 0x4040;
    const REGISTER_WRITE: u32 = 0xC0C0;
    /// The chip gets its settings, so from now on data commands work.
    static CONFIGURED: AtomicBool = AtomicBool::new(false);
    // `esp-hal` uses the number for data here. ESP-IDF has this one.
    let dummy_bits = if command_word == REGISTER_READ { REGISTER_DUMMY } else { dummy_bits };
    // SAFETY: the arguments of the caller.
    unsafe {
        rom_command(
            block,
            mode,
            command_word,
            command_bits,
            address,
            address_bits,
            dummy_bits,
            send,
            send_bits,
            receive,
            receive_bits,
            chip_selects,
            is_write_erase,
        );
    }
    if command_word == REGISTER_WRITE {
        CONFIGURED.store(true, Relaxed);
    }
    if command_word != REGISTER_READ || address != 0 || !CONFIGURED.load(Relaxed) {
        return;
    }
    // Does PSRAM keep what is written?
    let sent = [0x5a6b_7c8d_u32; PART];
    let mut received = [0; PART];
    // SAFETY: nothing uses PSRAM before `esp-hal` has set it up. The caller reads the mode registers 0 and 1 here,
    // one byte each.
    unsafe {
        command(SYNC_WRITE, 0, WRITE_DUMMY, sent.as_ptr(), null_mut());
        command(SYNC_READ, 0, READ_DUMMY, null(), received.as_mut_ptr());
        let works = received.as_ptr().read_volatile() == sent[0];
        let register = receive.cast::<u8>().add(1);
        let value = register.read();
        VENDOR.store(if works { value & VENDOR_BITS } else { NO_CHIP }, Relaxed);
        register.write(value & !VENDOR_BITS | if works { VENDOR_AP } else { 0 });
    }
}

/// Writes the pattern that [`good_settings`] reads.
///
/// # Safety
/// The first 64 bytes of PSRAM must be unused. The caches must be off, and the caller in RAM.
#[inline(always)]
unsafe fn write_pattern() {
    // SAFETY: promised by the caller. The ROM function runs from ROM, and all data is in internal RAM.
    unsafe {
        set_speed(&LOW_SPEED);
        set_delay(NO_DELAY);
        set_extra_dummy(0);
        let words = [TEST_WORD; PART];
        change(SPI1 + DDR, FMEM_VAR_DUMMY, FMEM_VAR_DUMMY);
        let mut part = 0;
        while part < PARTS {
            command(SYNC_WRITE, part, WRITE_DUMMY, words.as_ptr(), null_mut());
            part += 1;
        }
        change(SPI1 + DDR, FMEM_VAR_DUMMY, 0);
        change(SPI0 + SMEM_TIMING_CALI, 0, TIMING_CLK_ENA);
    }
}
/// Reads the pattern with each setting, at the speed that is set. Returns the settings that worked, as bits.
///
/// # Safety
/// As for [`write_pattern`]. The settings must be in RAM.
#[inline(always)]
unsafe fn good_settings(settings: *const Setting) -> u16 {
    // SAFETY: as above.
    unsafe {
        let rom_dummy = &raw mut (*rom_spiflash_legacy_data).dummy_len_plus[1];
        let own_dummy = rom_dummy.read_volatile();
        let mut good = 0;
        let mut number = 0;
        while number < SETTINGS.len() {
            let setting = settings.add(number).read_volatile();
            set_delay(setting);
            rom_dummy.write_volatile(own_dummy + setting.extra_dummy);
            let mut words = [0; PART];
            let mut same = true;
            let mut part = 0;
            while part < PARTS {
                let mut n = 0;
                while n < 16 {
                    write(SPI1 + W0 + n * 4, 0);
                    n += 1;
                }
                command(SYNC_READ, part, READ_DUMMY, null(), words.as_mut_ptr());
                n = 0;
                while n < PART {
                    let word = words.as_mut_ptr().add(n);
                    same &= word.read_volatile() == TEST_WORD;
                    // Of the pattern, no bit may be left for the next round.
                    word.write_volatile(0);
                    n += 1;
                }
                part += 1;
            }
            if same {
                good |= 1 << number;
            }
            number += 1;
        }
        rom_dummy.write_volatile(own_dummy);
        good
    }
}
/// Safe values before the caches come back.
#[inline(always)]
unsafe fn end_measurement() {
    // SAFETY: as above. The ROM leaves 32-bit addresses on, and the flash has 24 bits.
    unsafe {
        change(SPI1 + CACHE_FCTRL, CACHE_USR_CMD_4BYTE, 0);
        set_speed(&LOW_SPEED);
        set_delay(NO_DELAY);
    }
}
/// Returns the settings that work at 80 MHz, as bits.
///
/// # Safety
/// The first 64 bytes of PSRAM must be unused. Interrupts must be off, and the other core must not run.
#[esp_hal::ram]
unsafe fn measure() -> u16 {
    // SAFETY: promised by the caller.
    unsafe {
        without_caches(|| {
            write_pattern();
            set_speed(&HIGH_SPEED);
            let good = good_settings((&raw const RAM_SETTINGS).cast());
            end_measurement();
            good
        })
    }
}

unsafe extern "C" {
    fn esp_rom_regi2c_read(block: u8, host: u8, register: u8) -> u8;
    fn rom_i2c_writeReg(block: u8, host: u8, register: u8, value: u8);
    fn ets_delay_us(us: u32);
}
/// The PLL, from which CPU and memory get their clocks, and its registers.
const PLL: (u8, u8) = (0x66, 1);
const PLL_REFERENCE: u8 = 2;
const PLL_MULTIPLIER: u8 = 3;
const PLL_BIAS: u8 = 9;
const PLL_CONTROL: usize = 0x6000_E040;
const PLL_CALIBRATE: u32 = 1 << 3;
const PLL_HOLD: u32 = 1 << 2;
const PLL_CALIBRATED: u32 = 1 << 24;
const CPU_CLOCK: usize = 0x600C_0010;
const CPU_CLOCK_SELECT: u32 = 3;
const CLOCK_SOURCE: usize = 0x600C_0060;
const FROM_PLL: u32 = 1 << 10;
const SOURCE: u32 = 3 << 10;
/// The USB port, whose clock comes from the PLL too, and its pull-up on D+.
const USB_CONFIG: usize = 0x6003_8018;
const USB_OWN_PULL: u32 = 1 << 8;
const USB_PULL_UP: u32 = 1 << 9;

#[inline(always)]
unsafe fn set_pll(reference: u8, multiplier: u8, bias: u8) {
    // SAFETY: the caller passes valid values, as `clk_ll_bbpll_set_frequency_for_mspi_tuning` in ESP-IDF does.
    unsafe {
        // The CPU must not lose its clock.
        change(CLOCK_SOURCE, SOURCE, 0);
        change(PLL_CONTROL, PLL_HOLD, 0);
        change(PLL_CONTROL, 0, PLL_CALIBRATE);
        rom_i2c_writeReg(PLL.0, PLL.1, PLL_REFERENCE, reference);
        rom_i2c_writeReg(PLL.0, PLL.1, PLL_MULTIPLIER, multiplier);
        rom_i2c_writeReg(PLL.0, PLL.1, PLL_BIAS, bias);
        while read(PLL_CONTROL) & PLL_CALIBRATED == 0 {}
        ets_delay_us(10);
        change(PLL_CONTROL, PLL_CALIBRATE, 0);
        change(PLL_CONTROL, 0, PLL_HOLD);
        change(CLOCK_SOURCE, SOURCE, FROM_PLL);
    }
}
/// Tries the settings for 120 MHz with a PLL of 424 to 600 MHz. A quarter of that is the clock of PSRAM. A setting
/// that works at many clocks also works when the chip gets warmer or colder.
///
/// # Safety
/// As for [`measure`].
#[esp_hal::ram]
unsafe fn measure_fast() -> [u16; FAST_CLOCKS] {
    // SAFETY: promised by the caller.
    unsafe {
        without_caches(|| {
            write_pattern();
            // A computer must see that the port is gone. Otherwise it no longer answers until someone unplugs it.
            let usb = read(USB_CONFIG);
            write(USB_CONFIG, usb & !USB_PULL_UP | USB_OWN_PULL);
            ets_delay_us(10_000);
            // Otherwise the CPU would run at up to 300 MHz.
            let cpu = read(CPU_CLOCK) & CPU_CLOCK_SELECT;
            change(CPU_CLOCK, CPU_CLOCK_SELECT, 0);
            let reference = esp_rom_regi2c_read(PLL.0, PLL.1, PLL_REFERENCE);
            let multiplier = esp_rom_regi2c_read(PLL.0, PLL.1, PLL_MULTIPLIER);
            let bias = esp_rom_regi2c_read(PLL.0, PLL.1, PLL_BIAS);
            set_speed(&FAST_SPEED);
            let mut good = [0u16; FAST_CLOCKS];
            let mut n = 0;
            while n < FAST_CLOCKS {
                // 40 MHz * (multiplier + 4) / 10
                set_pll(reference & !0xF | 9, (102 + 2 * n) as u8, bias & !3 | 2);
                good.as_mut_ptr().add(n).write_volatile(good_settings((&raw const RAM_FAST_SETTINGS).cast()));
                n += 1;
            }
            set_pll(reference, multiplier, bias);
            change(CPU_CLOCK, CPU_CLOCK_SELECT, cpu);
            write(USB_CONFIG, usb);
            end_measurement();
            good
        })
    }
}
