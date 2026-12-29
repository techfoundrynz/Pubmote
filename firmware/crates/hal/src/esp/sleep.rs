//! Deep sleep and its wake sources. `esp-hal` does the sleep itself; the pads
//! and wake sources are set here, because it does not let us choose EXT0 or EXT1.
use super::{gpio, log, psram, system, ulp};
use crate::{
    EspErr, EspResult, Pull, ResetReason, Retained,
    wake_sampler::{Bus, EXT_EVENT0_TRIG, EXT_EVENT1_TRIG, SENS_IOMUX_CLK_EN, SENS_SAR_PERI_CLK_GATE_CONF_REG, pad},
    wakeup,
};
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
use esp_hal::{
    peripherals::{CPU_CTRL, LPWR, RTC_IO, RTC_TIMER},
    rtc_cntl::{
        Rtc, RwdtStage, WakeupSource,
        sleep::{LowPower, RtcSleepConfig},
    },
    system::{Cpu, CpuControl},
    time::{Duration, Instant},
};
use esp_sync::raw::{RawLock, SingleCoreInterruptLock};

/// `RTC_TIMER_TRIG_EN` of ESP-IDF.
const TIMER_TRIG: u32 = 1 << 3;

/// Why the chip woke, as bits of [`wakeup`].
pub fn wakeup_causes() -> u32 {
    if system::reset_reason() != ResetReason::DeepSleep {
        return wakeup::UNDEFINED;
    }
    let cause = LPWR::regs().slp_wakeup_cause().read().bits();
    let mut causes = 0;
    if cause & EXT_EVENT0_TRIG != 0 {
        causes |= wakeup::EXT0;
    }
    if cause & EXT_EVENT1_TRIG != 0 {
        causes |= wakeup::EXT1;
    }
    if cause & TIMER_TRIG != 0 {
        causes |= wakeup::TIMER;
    }
    causes
}
static EXT1_STATUS: AtomicU32 = AtomicU32::new(0);
/// Must run before `esp_hal::init`. That releases the pads while EXT1 still watches them, and a pad without its
/// input reads low. The status then shows a button press that never happened, for example when a charger woke the
/// chip.
pub fn save_ext1_wakeup_status() {
    if wakeup_causes() & wakeup::EXT1 != 0 {
        EXT1_STATUS.store(LPWR::regs().ext_wakeup1_status().read().ext_wakeup1_status().bits(), Relaxed);
    }
}
/// The GPIOs that woke the chip by EXT1, 0 for another cause.
pub fn ext1_wakeup_status() -> u64 {
    // Pad numbers and GPIO numbers are the same on this chip.
    EXT1_STATUS.load(Relaxed) as u64
}

fn change_pad(pin: i32, clear: u32, set: u32) {
    if !gpio::is_rtc(pin) {
        return;
    }
    let bus = ulp::Registers;
    let clock = bus.read(SENS_SAR_PERI_CLK_GATE_CONF_REG);
    bus.write(SENS_SAR_PERI_CLK_GATE_CONF_REG, clock | SENS_IOMUX_CLK_EN);
    let register = pad::register(pin as u32);
    bus.write(register, bus.read(register) & !clear | set);
}
/// The pull resistors of an RTC pad, for deep sleep.
pub fn rtc_pull(pin: i32, pull: Pull) {
    let set = match pull {
        Pull::None => 0,
        Pull::Up => pad::PULL_UP,
        Pull::Down => pad::PULL_DOWN,
    };
    change_pad(pin, pad::PULL_UP | pad::PULL_DOWN, set);
}
/// Ends the hold of an RTC pad.
pub fn rtc_hold_release(pin: i32) {
    gpio::hold(pin, false);
}
/// Gives an RTC pad back to the digital GPIO matrix.
pub fn rtc_release(pin: i32) {
    change_pad(pin, pad::MUX_SEL, 0);
}
/// Connects a pad to the RTC input that the wake logic reads.
fn rtc_input(pin: i32) {
    change_pad(pin, 3 << pad::FUN_SEL_S, pad::MUX_SEL | pad::FUN_IE);
}

const NO_PIN: u32 = u32::MAX;
/// Wake sources for the next sleep.
static EXT0: [AtomicU32; 2] = [AtomicU32::new(NO_PIN), AtomicU32::new(0)];
static EXT1: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
/// 0 for no timer.
static WAKE_AFTER_MS: AtomicU32 = AtomicU32::new(0);

/// Wakes at a level on one pad. Keeps the RTC peripherals powered.
pub fn enable_ext0(pin: i32, level: bool) -> EspResult {
    if !gpio::is_rtc(pin) {
        return Err(EspErr::INVALID_ARG);
    }
    EXT0[0].store(pin as u32, Relaxed);
    EXT0[1].store(level as u32, Relaxed);
    Ok(())
}
/// Wakes when any pad of the mask is high, or any is low.
pub fn enable_ext1(pins: u64, any_high: bool) -> EspResult {
    if pins == 0 || pins >> 22 != 0 {
        return Err(EspErr::INVALID_ARG);
    }
    EXT1[0].store(pins as u32, Relaxed);
    EXT1[1].store(any_high as u32, Relaxed);
    Ok(())
}
/// Also wakes this time after the next sleep begins. 0 for never.
pub fn wake_after(ms: u32) {
    WAKE_AFTER_MS.store(ms, Relaxed);
}

/// Arms EXT0 and EXT1 with the steps of ESP-IDF. Returns true when
/// the RTC peripherals must stay powered.
fn arm_wake_sources() -> bool {
    let rtc = LPWR::regs();
    let mut sources = 0;
    let (ext0, ext0_level) = (EXT0[0].load(Relaxed), EXT0[1].load(Relaxed) != 0);
    let keep_peripherals = ext0 != NO_PIN;
    if keep_peripherals {
        sources |= EXT_EVENT0_TRIG;
        // SAFETY: a valid pad number.
        RTC_IO::regs().ext_wakeup0().modify(|_, w| unsafe { w.sel().bits(ext0 as u8) });
        rtc.ext_wakeup_conf().modify(|_, w| w.ext_wakeup0_lv().bit(ext0_level));
        rtc_input(ext0 as i32);
    }
    let (ext1, any_high) = (EXT1[0].load(Relaxed), EXT1[1].load(Relaxed) != 0);
    if ext1 != 0 {
        sources |= EXT_EVENT1_TRIG;
        for pin in (0..22).filter(|pin| ext1 >> pin & 1 != 0) {
            rtc_input(pin);
            // The hold keeps the input and its pull when the RTC peripherals lose power.
            if !keep_peripherals {
                gpio::hold(pin, true);
            }
        }
        rtc.ext_wakeup1().modify(|_, w| w.status_clr().set_bit());
        // SAFETY: only valid pads, checked by `enable_ext1`.
        rtc.ext_wakeup1().modify(|_, w| unsafe { w.sel().bits(ext1) });
        rtc.ext_wakeup_conf().modify(|_, w| w.ext_wakeup1_lv().bit(any_high));
    }
    if sources == 0 {
        // Only a reset ends this sleep. `esp-hal` does not sleep without a source, so it gets one that
        // never comes: EXT1 for any high pad out of none.
        sources = EXT_EVENT1_TRIG;
        // SAFETY: no pad is always valid.
        rtc.ext_wakeup1().modify(|_, w| unsafe { w.sel().bits(0) });
        rtc.ext_wakeup_conf().modify(|_, w| w.ext_wakeup1_lv().set_bit());
    }
    // SAFETY: bits of `WakeupSource`. `esp-hal` reads the sources back from here.
    rtc.wakeup_state().modify(|_, w| unsafe { w.wakeup_ena().bits(sources) });
    keep_peripherals
}

/// ESP-IDF's value for the core voltage in deep sleep.
const DBG_ATTEN_DEEPSLEEP_DEFAULT: u8 = 14;

/// Sleeps until an enabled wake source, then starts the firmware from the
/// beginning. Call it on core 0: the other core stays stopped until the firmware starts it again, and only core 0
/// starts on its own.
pub fn deep_sleep() -> ! {
    assert_eq!(Cpu::current(), Cpu::ProCpu);
    log::flush_polling();
    ulp::install_wake_stub();
    let keep_peripherals = arm_wake_sources();
    let rtc = LPWR::regs();
    // RTC memory keeps its data in low-power mode.
    rtc.pwc().modify(|_, w| w.slowmem_force_lpu().set_bit().fastmem_force_lpu().set_bit());
    // A reset if the chip does not get into sleep. The hardware stops this watchdog during sleep.
    // SAFETY: nothing else uses the RTC driver, and this function does not return.
    let mut watchdog = Rtc::new(unsafe { RTC_TIMER::steal() });
    watchdog.rwdt.set_timeout(RwdtStage::Stage0, Duration::from_secs(1));
    watchdog.rwdt.enable();
    watchdog.rwdt.feed();

    // The default of ESP-IDF, not the lowest power mode of `esp-hal`: without the RTC regulator,
    // RTC pads do not work as inputs and RTC memory loses data when it is hot.
    let mut config = RtcSleepConfig::deep();
    config.set_rtc_regulator_fpu(true);
    config.set_dbg_atten_slp(DBG_ATTEN_DEEPSLEEP_DEFAULT);
    config.set_rtc_peri_pd_en(!keep_peripherals);

    // `sleep_deep` switches the CPU to the crystal, and that also changes the clock of flash and PSRAM, where the
    // code runs. ESP-IDF stops the other core and slows the memory down first.
    // SAFETY: nothing else uses this driver any more.
    let cores = CpuControl::new(unsafe { CPU_CTRL::steal() });
    // This waits until core 1 holds no lock. The next start releases it.
    cores.park_other_core().keep_parked();
    watchdog.rwdt.feed(); // The wait can take as long as an erase of the flash.
    // SAFETY: as above.
    let mut sleep = LowPower::new(unsafe { LPWR::steal() });
    let wake_after = WAKE_AFTER_MS.load(Relaxed);
    if wake_after != 0 {
        // This adds the timer to the sources from above.
        sleep.set_wakeup_deadline(Instant::now() + Duration::from_millis(wake_after as u64));
        // Without the hook of `esp-hal`, which keeps the RTC peripherals on. The timer is not one of them.
        WakeupSource::Timer.enable_with_hooks(None, None);
    }
    // SAFETY: interrupts stay off for good, and the other core does not run.
    unsafe {
        let _ = SingleCoreInterruptLock.enter();
        psram::slow_down();
    }
    sleep.sleep_deep(config)
}

/// Converts to cycles of the RTC slow clock, with the calibration of the boot.
pub(super) fn slow_clock_cycles(us: u32) -> u32 {
    let period = LPWR::regs().store1().read().bits().max(1); // Microseconds, 19 fractional bits.
    (((us as u64) << 19) / period as u64) as u32
}

/// Every reset except a wake from deep sleep loads it from the image again.
#[esp_hal::ram(unstable(rtc_slow))]
static mut POWER_CONNECTED: u32 = 0;
/// Only power-on clears it.
#[esp_hal::ram(unstable(rtc_slow, persistent))]
static mut SHIPPING_ERROR: u32 = 0;

fn word(name: Retained) -> *mut u32 {
    match name {
        Retained::PowerConnected => &raw mut POWER_CONNECTED,
        Retained::ShippingError => &raw mut SHIPPING_ERROR,
    }
}
/// A word that survives deep sleep.
pub fn retained(name: Retained) -> u32 {
    // SAFETY: a static. Aligned words are read and written whole.
    unsafe { word(name).read_volatile() }
}
pub fn set_retained(name: Retained, value: u32) {
    // SAFETY: as above.
    unsafe { word(name).write_volatile(value) }
}
