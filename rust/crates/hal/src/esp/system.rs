use crate::{ChipVersion, ResetReason};
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
use esp_hal::{
    efuse::{self, DISABLE_BLK_VERSION_MAJOR, DISABLE_WAFER_VERSION_MAJOR},
    peripherals::LPWR,
    rtc_cntl::SocResetReason,
    system::{Cpu, software_reset},
};

static REASON: AtomicU32 = AtomicU32::new(ResetReason::Unknown as u32);

/// `esp_restart`.
pub fn restart() -> ! {
    software_reset()
}
pub fn reset_reason() -> ResetReason {
    from_number(REASON.load(Relaxed))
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

// The hint survives a software reset in RTC_CNTL_STORE6, in ESP-IDF's format, so both firmwares
// understand each other's hint.
const HINT_VALID: u32 = 1 << 31;
/// Tells the next boot why the software reset happened. Used by the panic handler.
#[esp_hal::ram]
pub(super) fn set_reset_hint(reason: ResetReason) {
    let n = reason as u32;
    // SAFETY: STORE6 is free for this use, as in ESP-IDF.
    LPWR::regs().store6().write(|w| unsafe { w.bits(n | n << 16 | HINT_VALID) });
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
