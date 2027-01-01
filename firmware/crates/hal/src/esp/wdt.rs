//! The task watchdog and the interrupt watchdog of ESP-IDF, on the watchdogs of the two timer groups.
//!
//! Task watchdog (timer group 0): every [`Wdt`] and the idle context of each core must report within
//! 5 s. Otherwise it prints who is late and the late core panics. If even that hangs, the hardware
//! resets the chip after 10 s.
//!
//! Interrupt watchdog (timer group 1): each core must be able to run a level 1 interrupt within 300 ms.
//! ESP-IDF counts its tick interrupts. There is no tick here, so a timer interrupt on each core does it.
//! A flash erase holds interrupts back on both cores for up to one block (ESP-IDF erases block by block
//! with interrupts from RAM still running). So the first timeout only counts, and a second one without a
//! sign of life in between panics. The hardware resets after 3 s.
//!
//! Until both run, the watchdog of the RTC domain guards the start, as the bootloader's does before.
//!
//! Both signal through CPU interrupt 24 (level 4, as ESP-IDF's), on both cores at once. Its handler gets
//! the registers of the code it interrupted, which the panic output needs.
use super::{panic, sync::Critical, system::set_reset_hint, task, time::delay_us as rom_delay_us};
use crate::{ResetReason, watchdog_table::WatchdogTable};
use core::ffi::CStr;
use esp_hal::{
    interrupt::{InterruptHandler, Priority},
    peripherals::{INTERRUPT_CORE0, INTERRUPT_CORE1, Interrupt, RTC_TIMER, SYSTIMER, TIMG0, TIMG1},
    rtc_cntl::{Rtc, RwdtStage, RwdtStageAction},
    system::Cpu,
    time::Duration,
    timer::{PeriodicTimer, systimer::SystemTimer, timg::TimerGroup},
};
use xtensa_lx_rt::exception::Context;

const TAG: &CStr = c"task_wdt";
const TASK_TIMEOUT_MS: u32 = 5000;
const INTERRUPT_TIMEOUT_MS: u32 = 300;
/// Three signs of life in each timeout.
const ALIVE_PERIOD_MS: u64 = 100;
const HARD_RESET_MS: u32 = 3000;
const TICKS_PER_MS: u32 = 2;
const CPU_INTERRUPT: u8 = 24;

struct State {
    table: WatchdogTable,
    /// Cores that ran an interrupt since the last feed of the interrupt watchdog.
    alive: [bool; 2],
    strikes: u8,
    /// The core that must panic, and why.
    verdict: Option<(usize, ResetReason)>,
}
static STATE: Critical<State> =
    Critical::new(State { table: WatchdogTable::new(), alive: [false; 2], strikes: 0, verdict: None });

macro_rules! unlocked {
    ($group:expr, $change:expr) => {{
        // SAFETY: the key opens the watchdog registers, and any other value closes them.
        $group.wdtwprotect().write(|w| unsafe { w.bits(0x50D8_3AA1) });
        $change;
        $group.wdtwprotect().write(|w| unsafe { w.bits(0) });
    }};
}
macro_rules! feed {
    ($group:expr) => {
        // SAFETY: any value restarts the timer.
        unlocked!($group, $group.wdtfeed().write(|w| unsafe { w.bits(1) }))
    };
}
macro_rules! start {
    ($group:expr, $interrupt_ms:expr, $reset_ms:expr) => {{
        const INTERRUPT: u8 = 1;
        const RESET_SYSTEM: u8 = 3;
        // SAFETY: the values are in range: 80 MHz / 40000 gives two ticks in a millisecond.
        unlocked!($group, unsafe {
            $group.wdtconfig1().write(|w| w.wdt_clk_prescale().bits(40_000));
            $group.wdtconfig(0).write(|w| w.bits($interrupt_ms * TICKS_PER_MS));
            $group.wdtconfig(1).write(|w| w.bits($reset_ms * TICKS_PER_MS));
            $group.wdtfeed().write(|w| w.bits(1));
            $group.int_clr().write(|w| w.wdt().clear_bit_by_one());
            $group.int_ena().modify(|_, w| w.wdt().set_bit());
            $group.wdtconfig0().write(|w| {
                // On by default. Then stage 0 of timer group 0 resets the chip at once, without a report.
                w.wdt_flashboot_mod_en().clear_bit();
                w.wdt_stg0().bits(INTERRUPT).wdt_stg1().bits(RESET_SYSTEM);
                w.wdt_sys_reset_length().bits(7).wdt_cpu_reset_length().bits(7).wdt_en().set_bit()
            });
        });
    }};
}

/// An entry in the task watchdog. The holder must call [`feed`](Wdt::feed) at least every 5 s, or the
/// remote restarts. Dropping it ends the supervision.
pub struct Wdt(u8);
impl Wdt {
    /// Panics when there are too many entries.
    pub fn new(name: &'static CStr) -> Self {
        let core = Cpu::current() as u8;
        Wdt(STATE.with(|s| s.table.add(name, core)).expect("too many watchdog entries"))
    }
    pub fn feed(&self) {
        STATE.with(|s| {
            if s.table.feed(self.0) {
                feed!(TIMG0::regs());
            }
        });
    }
}
impl Drop for Wdt {
    fn drop(&mut self) {
        STATE.with(|s| {
            if s.table.remove(self.0) {
                feed!(TIMG0::regs());
            }
        });
    }
}

/// The same time as in the bootloader.
const BOOT_TIMEOUT_S: u64 = 9;
fn rtc_watchdog(use_it: impl FnOnce(&mut esp_hal::rtc_cntl::Rwdt)) {
    // SAFETY: only the start uses it, and later the panic handler or deep sleep, which do not return.
    use_it(&mut Rtc::new(unsafe { RTC_TIMER::steal() }).rwdt);
}
/// Resets the chip if the start hangs. `esp_hal::init` stops the watchdog of the bootloader, so call this right
/// after it. [`start`] ends it.
pub(super) fn guard_boot() {
    rtc_watchdog(|watchdog| {
        watchdog.set_timeout(RwdtStage::Stage0, Duration::from_secs(BOOT_TIMEOUT_S));
        watchdog.enable();
        // Not the RTC domain, which holds the mark of `psram` about a start that hangs.
        watchdog.set_stage_action(RwdtStage::Stage0, RwdtStageAction::ResetCore);
        watchdog.feed();
    });
}
/// See [`crate::system::reset_rtc_domain`].
pub(super) fn reset_rtc_domain() -> ! {
    rtc_watchdog(|watchdog| {
        watchdog.set_timeout(RwdtStage::Stage0, Duration::from_millis(100));
        watchdog.enable();
        watchdog.set_stage_action(RwdtStage::Stage0, RwdtStageAction::ResetSystem);
        watchdog.feed();
    });
    loop {
        core::hint::spin_loop();
    }
}
/// Starts both watchdogs. Call on core 0 once both cores ran [`start_core`].
pub(super) fn start() {
    // Keeps the clock of timer group 1 on.
    // SAFETY: nothing else uses timer group 1.
    core::mem::forget(TimerGroup::new(unsafe { TIMG1::steal() }));
    start!(TIMG0::regs(), TASK_TIMEOUT_MS, 2 * TASK_TIMEOUT_MS);
    start!(TIMG1::regs(), INTERRUPT_TIMEOUT_MS, HARD_RESET_MS);
    rtc_watchdog(|watchdog| watchdog.disable());
}
/// Prepares the calling core: the watchdog interrupt, and the signs of life for the other one.
pub(super) fn start_core() {
    let core = Cpu::current();
    // SAFETY: CPU interrupt 24 belongs to this module. The map registers of one core are only written by
    // that core while it starts.
    unsafe {
        for source in [Interrupt::TG0_WDT_LEVEL, Interrupt::TG1_WDT_LEVEL] {
            match core {
                Cpu::ProCpu => {
                    INTERRUPT_CORE0::regs().core_0_intr_map(source as usize).write(|w| w.map().bits(CPU_INTERRUPT))
                }
                Cpu::AppCpu => {
                    INTERRUPT_CORE1::regs().core_1_intr_map(source as usize).write(|w| w.map().bits(CPU_INTERRUPT))
                }
            };
        }
        xtensa_lx::interrupt::enable_mask(1 << CPU_INTERRUPT);
    }
    // SAFETY: nothing else uses the alarms 1 and 2 of the system timer.
    let timer = SystemTimer::new(unsafe { SYSTIMER::steal() });
    let (alarm, handler) = match core {
        Cpu::ProCpu => (timer.alarm1, InterruptHandler::new(alive_0, Priority::Priority1)),
        Cpu::AppCpu => (timer.alarm2, InterruptHandler::new(alive_1, Priority::Priority1)),
    };
    let mut alarm = PeriodicTimer::new(alarm);
    alarm.set_interrupt_handler(handler);
    alarm.start(Duration::from_millis(ALIVE_PERIOD_MS)).unwrap();
    alarm.listen();
    core::mem::forget(alarm);
}
#[esp_hal::ram]
extern "C" fn alive_0() {
    SYSTIMER::regs().int_clr().write(|w| w.target(1).clear_bit_by_one());
    alive(0);
}
#[esp_hal::ram]
extern "C" fn alive_1() {
    SYSTIMER::regs().int_clr().write(|w| w.target(2).clear_bit_by_one());
    alive(1);
}
#[esp_hal::ram]
fn alive(core: usize) {
    STATE.with(|s| {
        s.alive[core] = true;
        if s.alive == [true; 2] {
            s.alive = [false; 2];
            s.strikes = 0;
            feed!(TIMG1::regs());
        }
    });
}

/// Call before each flash operation. It holds interrupts back on both cores, for up to 400 ms, and several
/// may follow each other closely. ESP-IDF's watchdog stays fed, because its tick runs from RAM meanwhile.
pub(super) fn before_flash_operation() {
    STATE.with(|s| {
        s.alive = [false; 2];
        s.strikes = 0;
        feed!(TIMG1::regs());
    });
}

/// CPU interrupt 24, on both cores. Must be in RAM: the vectors call it directly.
#[unsafe(no_mangle)]
#[esp_hal::ram]
extern "C" fn level4_interrupt(frame: &mut Context) {
    let core = Cpu::current() as usize;
    task::note_running(core);
    // With a verdict the request stays on, so that the other core also gets here.
    let verdict = STATE.with(|s| {
        if s.verdict.is_some() {
            return s.verdict;
        }
        if TIMG1::regs().int_st().read().wdt().bit() {
            feed!(TIMG1::regs());
            s.strikes += 1;
            if s.strikes >= 2 {
                // The core that gave no sign of life. If both are stuck, core 0 reports.
                s.verdict = Some((if s.alive[0] { 1 } else { 0 }, ResetReason::IntWdt));
            } else {
                TIMG1::regs().int_clr().write(|w| w.wdt().clear_bit_by_one());
            }
        }
        if TIMG0::regs().int_st().read().wdt().bit() {
            feed!(TIMG0::regs());
            if s.verdict.is_none() && s.table.late().next().is_some() {
                let own = s.table.late().any(|e| e.core as usize == core);
                s.verdict = Some((if own { core } else { 1 - core }, ResetReason::TaskWdt));
                return s.verdict;
            }
            TIMG0::regs().int_clr().write(|w| w.wdt().clear_bit_by_one());
        }
        s.verdict
    });
    let Some((guilty, reason)) = verdict else { return };
    if guilty != core {
        // The other core prints its own state and stops this one. If it cannot, because it does not take
        // interrupts any more, this core reports instead.
        rom_delay_us(200_000);
    }
    // Not by the other core, which this one would stop before the report is complete.
    if matches!(reason, ResetReason::TaskWdt) {
        print_late_tasks();
    }
    set_reset_hint(reason);
    let text = match (reason, guilty) {
        (ResetReason::TaskWdt, _) => panic::Reason::TaskWatchdog,
        (_, 0) => panic::Reason::Pseudo("Interrupt wdt timeout on CPU0"),
        (_, _) => panic::Reason::Pseudo("Interrupt wdt timeout on CPU1"),
    };
    panic::handle(frame, text)
}
fn print_late_tasks() {
    // Gives the other core time to note what it runs.
    rom_delay_us(1000);
    let mut late = [None; 32];
    STATE.with(|s| {
        for (slot, entry) in late.iter_mut().zip(s.table.late()) {
            *slot = Some(*entry);
        }
    });
    crate::loge!(TAG, "Task watchdog got triggered. The following tasks/users did not reset the watchdog in time:");
    for entry in late.iter().flatten() {
        crate::loge!(TAG, " - {} (CPU {})", entry.name.to_str().unwrap_or("?"), entry.core);
    }
    crate::loge!(TAG, "Tasks currently running:");
    for core in 0..2 {
        crate::loge!(TAG, "CPU {core}: {}", task::running_name(core));
    }
    crate::loge!(TAG, "Aborting.");
}
/// For the panic handler, which arms the RTC watchdog instead.
#[esp_hal::ram]
pub(super) fn stop() {
    unlocked!(TIMG0::regs(), TIMG0::regs().wdtconfig0().modify(|_, w| w.wdt_en().clear_bit()));
    unlocked!(TIMG1::regs(), TIMG1::regs().wdtconfig0().modify(|_, w| w.wdt_en().clear_bit()));
}
