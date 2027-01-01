use crate::{ChipVersion, ResetReason};
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
use esp_hal::{
    efuse::{self, DISABLE_BLK_VERSION_MAJOR, DISABLE_WAFER_VERSION_MAJOR},
    peripherals::LPWR,
    rtc_cntl::SocResetReason,
    system::{Cpu, software_reset},
};

static REASON: AtomicU32 = AtomicU32::new(ResetReason::Unknown as u32);

/// Restarts the chip. The last log lines go out first.
pub fn restart() -> ! {
    super::log::flush_polling();
    software_reset()
}
/// The note, and its complement as a check, because the memory holds random values after a power-on.
#[esp_hal::ram(unstable(rtc_slow, persistent))]
static mut RESTART_NOTE: [u32; 2] = [0; 2];
/// Leaves a note for the start after the next [`restart`].
pub fn set_restart_note(note: u32) {
    // SAFETY: aligned words in RTC memory. No reference to them exists.
    unsafe { (&raw mut RESTART_NOTE).write_volatile([note, !note]) };
}
/// The note, if this start follows a [`restart`]. The next call gives nothing, also after a crash.
pub fn take_restart_note() -> Option<u32> {
    // SAFETY: as above.
    let [note, check] = unsafe {
        let words = &raw mut RESTART_NOTE;
        let found = words.read_volatile();
        words.write_volatile([0; 2]);
        found
    };
    (check == !note && reset_reason() == ResetReason::Software).then_some(note)
}
/// Resets the chip together with the registers of the RTC domain, which every other reset by software leaves alone.
/// What stays are RTC memory, the analog blocks of the chip, and chips with their own supply. For tests.
pub fn reset_rtc_domain() -> ! {
    super::log::flush_polling();
    super::wdt::reset_rtc_domain()
}
/// Whether the last reset cleared the registers of the RTC domain, as a power-on does.
pub fn rtc_domain_is_fresh() -> bool {
    use SocResetReason::*;
    let reason = esp_hal::rtc_cntl::reset_reason(Cpu::ProCpu);
    matches!(reason, Some(ChipPowerOn | SysBrownOut | SysRtcWdt | SysSuperWdt | SysClkGlitch))
}
/// For the panic handler: resets without anything else. Not with `software_reset` of `esp-hal`, which waits for the lock
/// of the clocks. The code that crashed, or the stopped core, may hold it for good.
#[esp_hal::ram]
pub(super) fn reset() -> ! {
    unsafe extern "C" {
        fn software_reset();
    }
    // SAFETY: the function in the ROM only sets the reset bit of the RTC domain, so no other clock must run.
    unsafe { software_reset() };
    loop {
        core::hint::spin_loop();
    }
}
/// The first 9 hex digits of the hash of the ELF file, as ESP-IDF shows it. The image tool puts the hash
/// into the app descriptor, which is at the start of the read-only data.
pub(super) fn elf_sha256() -> [u8; 9] {
    const DESCRIPTOR: usize = 0x3C00_0020;
    const SHA256: usize = 144;
    let mut text = [0; 9];
    for (n, digit) in text.iter_mut().enumerate() {
        // SAFETY: mapped flash. Volatile, because the compiler only knows the zeros of the source.
        let byte = unsafe { ((DESCRIPTOR + SHA256 + n / 2) as *const u8).read_volatile() };
        *digit = b"0123456789abcdef"[(if n % 2 == 0 { byte >> 4 } else { byte & 15 }) as usize];
    }
    text
}
/// The code as the processor reads it, from [`code_in_psram`] or from flash. It starts at the same offset in a page
/// of 64 KB as in the image.
pub fn program_code() -> &'static [u8] {
    super::code_ram::code()
}
/// Whether the code runs from PSRAM.
pub fn code_in_psram() -> bool {
    super::code_ram::active()
}
pub fn reset_reason() -> ResetReason {
    from_number(REASON.load(Relaxed))
}
/// The temperature of the chip in °C. Only known while a radio is on.
pub fn temperature() -> Option<i32> {
    super::phy_track::temperature()
}
/// Hardware random number.
pub fn random() -> u32 {
    esp_hal::rng::Rng::new().random()
}
/// `efuse_hal_chip_revision` and `efuse_hal_blk_version`.
pub fn chip_version() -> ChipVersion {
    let chip = efuse::chip_revision();
    let (block_major, block_minor) = efuse::block_version();
    // On chips v0.0 with fuse data v1.1 the bits of the revision have another use.
    let first_silicon = chip.minor & 7 == 0 && (block_major, block_minor) == (1, 1);
    ChipVersion {
        revision: if first_silicon { 0 } else { chip.major as u16 * 100 + chip.minor as u16 },
        block_revision: block_major as u16 * 100 + block_minor as u16,
        ignore_max_revision: efuse::read_bit(DISABLE_WAFER_VERSION_MAJOR),
        ignore_max_block_revision: efuse::read_bit(DISABLE_BLK_VERSION_MAJOR),
    }
}

const REASONS: [ResetReason; 16] = [
    ResetReason::Unknown,
    ResetReason::PowerOn,
    ResetReason::Ext,
    ResetReason::Software,
    ResetReason::Panic,
    ResetReason::IntWdt,
    ResetReason::TaskWdt,
    ResetReason::Wdt,
    ResetReason::DeepSleep,
    ResetReason::Brownout,
    ResetReason::Sdio,
    ResetReason::Usb,
    ResetReason::Jtag,
    ResetReason::Efuse,
    ResetReason::PowerGlitch,
    ResetReason::CpuLockup,
];
fn from_number(n: u32) -> ResetReason {
    REASONS.get(n as usize).copied().unwrap_or(ResetReason::Unknown)
}

// The hint survives a software reset in RTC_CNTL_STORE6, in ESP-IDF's format. So it is also right
// in the first start after a change from or to firmware up to 0.12.
const HINT_VALID: u32 = 1 << 31;
/// Tells the next boot why the software reset happened. Used by the panic handler.
#[esp_hal::ram]
pub(super) fn set_reset_hint(reason: ResetReason) {
    let n = reason as u32;
    // SAFETY: STORE6 is free for this use, as in ESP-IDF.
    LPWR::regs().store6().write(|w| unsafe { w.bits(n | n << 16 | HINT_VALID) });
}
pub(super) fn has_reset_hint() -> bool {
    LPWR::regs().store6().read().bits() & HINT_VALID != 0
}
/// Reads the reset reason and clears the hint. Call it once, early.
pub(super) fn init_reset_reason() {
    let store = LPWR::regs().store6();
    let bits = store.read().bits();
    let hint = if bits & HINT_VALID != 0 && (bits >> 16) & 0x7FFF == bits & 0x7FFF {
        from_number(bits & 0x7FFF)
    } else {
        ResetReason::Unknown
    };
    let reason = match esp_hal::rtc_cntl::reset_reason(Cpu::ProCpu) {
        Some(SocResetReason::ChipPowerOn) => ResetReason::PowerOn,
        Some(SocResetReason::CpuSw | SocResetReason::CoreSw) => match hint {
            ResetReason::Panic | ResetReason::Brownout | ResetReason::TaskWdt | ResetReason::IntWdt => hint,
            _ => ResetReason::Software,
        },
        Some(SocResetReason::CoreDeepSleep) => ResetReason::DeepSleep,
        Some(SocResetReason::CoreMwdt0) => ResetReason::TaskWdt,
        Some(SocResetReason::CoreMwdt1) => ResetReason::IntWdt,
        Some(
            SocResetReason::CoreRtcWdt
            | SocResetReason::SysRtcWdt
            | SocResetReason::SysSuperWdt
            | SocResetReason::CpuRtcWdt
            | SocResetReason::CpuMwdt0
            | SocResetReason::CpuMwdt1,
        ) => ResetReason::Wdt,
        Some(SocResetReason::SysBrownOut) => ResetReason::Brownout,
        Some(SocResetReason::CoreUsbUart | SocResetReason::CoreUsbJtag) => ResetReason::Usb,
        _ => ResetReason::Unknown,
    };
    REASON.store(reason as u32, Relaxed);
    if hint != ResetReason::Unknown {
        // SAFETY: as above.
        store.write(|w| unsafe { w.bits(0) });
    }
}

/// Brownout detection at level 7: a system reset when the supply falls below about 2.44 V. ESP-IDF resets
/// from an interrupt and passes the reason in the hint. Here the hardware does it, as ESP-IDF does without
/// that interrupt, so it also works when the program hangs. The reason comes from the reset cause.
pub(super) fn init_brownout() {
    unsafe extern "C" {
        fn rom_i2c_writeReg_Mask(block: u8, host: u8, register: u8, high: u8, low: u8, data: u8);
    }
    const LEVEL: u8 = 7;
    /// The analog detector resets the whole chip, which looks like a power-on. The bootloader turns it on.
    const ANALOG_RESET: u32 = 1 << 1;
    let rtc = LPWR::regs();
    // SAFETY: the values that ESP-IDF uses. All fields are wide enough.
    unsafe {
        rtc.fib_sel().modify(|r, w| w.bits(r.bits() & !ANALOG_RESET));
        rtc.brown_out().modify(|_, w| {
            w.brown_out_ana_rst_en().clear_bit().brown_out_int_wait().bits(2);
            w.brown_out_close_flash_ena().set_bit().brown_out_pd_rf_ena().set_bit().brown_out_cnt_clr().set_bit()
        });
        rtc.brown_out().modify(|_, w| {
            w.brown_out_cnt_clr().clear_bit().brown_out_rst_wait().bits(0x3FF);
            w.brown_out_rst_ena().set_bit().brown_out_rst_sel().set_bit()
        });
        rom_i2c_writeReg_Mask(0x61, 1, 5, 2, 0, LEVEL);
    }
    rtc.brown_out().modify(|_, w| w.brown_out_ena().set_bit());
}
