//! What happens after a crash: ESP-IDF's register dump and backtrace, a core dump, and a restart.
//!
//! Every way to crash ends in [`handle`] with the registers of the crashed code: CPU exceptions, the
//! stack watchpoint, both watchdogs, and Rust panics, which cause an illegal instruction on purpose, as
//! `abort()` does in ESP-IDF.
use super::{console, coredump, log, system, task, time, wdt};
use crate::{
    ResetReason,
    coredump_format::{Registers, backtrace, is_memory},
};
use core::{
    cell::UnsafeCell,
    fmt::{self, Write},
    mem::MaybeUninit,
    sync::atomic::{AtomicBool, AtomicU8, Ordering::SeqCst},
};
use esp_hal::{
    peripherals::{LPWR, RTC_TIMER},
    rtc_cntl::{Rtc, RwdtStage, RwdtStageAction},
    system::Cpu,
    time::Duration,
};
use xtensa_lx_rt::exception::{Context, ExceptionCause};

pub(super) enum Reason {
    /// By number.
    Exception,
    /// The names that ESP-IDF gives to crashes without an exception number.
    Pseudo(&'static str),
    /// The watchdog printed its own lines already.
    TaskWatchdog,
}
/// Resets the chip if this module hangs.
const TIME_LIMIT_S: u64 = 10;
/// The second entry is for a crash while the panic is printed.
const MAX_ENTRIES: u8 = 2;

const EXCEPTIONS: [&str; 40] = [
    "IllegalInstruction",
    "Syscall",
    "InstructionFetchError",
    "LoadStoreError",
    "Level1Interrupt",
    "Alloca",
    "IntegerDivideByZero",
    "PCValue",
    "Privileged",
    "LoadStoreAlignment",
    "res",
    "res",
    "InstrPDAddrError",
    "LoadStorePIFDataError",
    "InstrPIFAddrError",
    "LoadStorePIFAddrError",
    "InstTLBMiss",
    "InstTLBMultiHit",
    "InstFetchPrivilege",
    "res",
    "InstrFetchProhibited",
    "res",
    "res",
    "res",
    "LoadStoreTLBMiss",
    "LoadStoreTLBMultihit",
    "LoadStorePrivilege",
    "res",
    "LoadProhibited",
    "StoreProhibited",
    "res",
    "res",
    "Cp0Dis",
    "Cp1Dis",
    "Cp2Dis",
    "Cp3Dis",
    "Cp4Dis",
    "Cp5Dis",
    "Cp6Dis",
    "Cp7Dis",
];

/// The message of a Rust panic. Fixed memory, because the heap may be broken.
struct Message {
    text: [u8; 256],
    len: usize,
}
impl Write for Message {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let count = s.len().min(self.text.len() - self.len);
        self.text[self.len..self.len + count].copy_from_slice(&s.as_bytes()[..count]);
        self.len += count;
        Ok(())
    }
}
struct Shared<T>(UnsafeCell<T>);
// SAFETY: `MESSAGE` belongs to the core that set `PANICKED`, `STACK` to the one that won `OWNER`.
unsafe impl<T> Sync for Shared<T> {}
static MESSAGE: Shared<Message> = Shared(UnsafeCell::new(Message { text: [0; 256], len: 0 }));
static PANICKED: AtomicBool = AtomicBool::new(false);
/// The crashed stack may be full, so the rest runs on this one.
static STACK: Shared<MaybeUninit<[u128; 384]>> = Shared(UnsafeCell::new(MaybeUninit::uninit()));

/// For the panic handler of the firmware.
pub fn panicked(info: &core::panic::PanicInfo) -> ! {
    if PANICKED.swap(true, SeqCst) {
        // The other core panics too, or printing panicked. The crash below reports that much.
    } else {
        // SAFETY: only the first panic gets here.
        let _ = write!(unsafe { &mut *MESSAGE.0.get() }, "{info}");
    }
    // SAFETY: an illegal instruction always enters the exception handler, which does not return.
    unsafe { core::arch::asm!("ill", options(noreturn)) }
}

#[unsafe(no_mangle)]
#[esp_hal::ram]
extern "C" fn __user_exception(_cause: ExceptionCause, frame: &mut Context) {
    handle(frame, Reason::Exception)
}
#[unsafe(no_mangle)]
#[esp_hal::ram]
extern "C" fn __double_exception(_cause: ExceptionCause, frame: &mut Context) {
    handle(frame, Reason::Pseudo("Double exception"))
}
/// Debug exceptions. The scheduler sets a watchpoint to the end of each stack.
#[unsafe(no_mangle)]
#[esp_hal::ram]
extern "C" fn level6_interrupt(frame: &mut Context) {
    handle(frame, Reason::Pseudo("Unhandled debug exception"))
}

struct Job<'a> {
    frame: &'a Context,
    reason: Reason,
    core: usize,
}
/// Reports the crash and restarts the chip.
#[esp_hal::ram]
pub(super) fn handle(frame: &Context, reason: Reason) -> ! {
    static ENTRIES: [AtomicU8; 2] = [AtomicU8::new(0), AtomicU8::new(0)];
    const NOBODY: u8 = 0xff;
    static OWNER: AtomicU8 = AtomicU8::new(NOBODY);
    // SAFETY: interrupts stay off for good.
    unsafe { core::arch::asm!("rsil {0}, 5", out(reg) _) };
    let core = Cpu::current() as usize;
    if OWNER.compare_exchange(NOBODY, core as u8, SeqCst, SeqCst).is_err_and(|owner| owner != core as u8) {
        // The other core reports its crash, stops this one and restarts the chip.
        loop {
            core::hint::spin_loop();
        }
    }
    if ENTRIES[core].fetch_add(1, SeqCst) >= MAX_ENTRIES {
        console::write_polling(b"Panic handler entered multiple times. Abort panic handling. Rebooting ...\n");
        system::reset();
    }
    // First the watchdog that also resets the RTC domain: a stalled core stays stalled in other resets.
    // SAFETY: nothing else runs any more.
    let mut rtc = Rtc::new(unsafe { RTC_TIMER::steal() });
    rtc.rwdt.set_timeout(RwdtStage::Stage0, Duration::from_secs(TIME_LIMIT_S));
    rtc.rwdt.set_stage_action(RwdtStage::Stage0, RwdtStageAction::ResetSystem);
    rtc.rwdt.enable();
    rtc.rwdt.set_timeout(RwdtStage::Stage0, Duration::from_secs(TIME_LIMIT_S));
    rtc.rwdt.feed();
    wdt::stop();
    time::delay_us(1);
    stall(1 - core);

    let job = Job { frame, reason, core };
    let top = STACK.0.get().wrapping_add(1).cast::<u8>().wrapping_sub(64);
    // SAFETY: `report` never returns, so nothing uses the old stack pointer again. Register windows that
    // still have to be saved go below the new stack pointer. A second crash starts at the top again.
    unsafe {
        core::arch::asm!(
            "mov a1, a13",
            "callx8 a12",
            in("a10") &raw const job,
            in("a12") report as extern "C" fn(&Job) -> !,
            in("a13") top,
            options(noreturn),
        )
    }
}
#[esp_hal::ram]
fn stall(core: usize) {
    let rtc = LPWR::regs();
    // SAFETY: these two values stop a core.
    unsafe {
        if core == 0 {
            rtc.sw_cpu_stall().modify(|_, w| w.sw_stall_procpu_c1().bits(0x21));
            rtc.options0().modify(|_, w| w.sw_stall_procpu_c0().bits(2));
        } else {
            rtc.sw_cpu_stall().modify(|_, w| w.sw_stall_appcpu_c1().bits(0x21));
            rtc.options0().modify(|_, w| w.sw_stall_appcpu_c0().bits(2));
        }
    }
}

/// Prints without locks and without the heap.
struct Console;
impl Write for Console {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        console::write_polling(s.as_bytes());
        Ok(())
    }
}
macro_rules! out {
    ($($arg:tt)*) => {{ let _ = write!(Console, $($arg)*); }};
}

pub(super) fn registers(c: &Context) -> Registers {
    Registers {
        pc: c.PC,
        ps: c.PS,
        a: [c.A0, c.A1, c.A2, c.A3, c.A4, c.A5, c.A6, c.A7, c.A8, c.A9, c.A10, c.A11, c.A12, c.A13, c.A14, c.A15],
        sar: c.SAR,
        exccause: c.EXCCAUSE,
        excvaddr: c.EXCVADDR,
        lbeg: c.LBEG,
        lend: c.LEND,
        lcount: c.LCOUNT,
    }
}
/// Reads a word of RAM. `None` for an address that would cause the next exception.
fn read_word(address: u32) -> Option<u32> {
    // SAFETY: a readable, aligned address.
    (is_memory(address) && address % 4 == 0).then(|| unsafe { (address as *const u32).read_volatile() })
}

extern "C" fn report(job: &Job) -> ! {
    static REPORTING: AtomicBool = AtomicBool::new(false);
    static DUMPING: AtomicBool = AtomicBool::new(false);
    log::flush_after_crash();
    let r = registers(job.frame);
    let is_panic = PANICKED.load(SeqCst) && !REPORTING.swap(true, SeqCst);
    // SAFETY: nothing writes the message any more.
    let message = unsafe { &*MESSAGE.0.get() };
    let message = str::from_utf8(&message.text[..message.len]).unwrap_or("panic message cut");

    let mut name = "";
    match &job.reason {
        _ if is_panic => {}
        Reason::Exception => {
            name = EXCEPTIONS.get(r.exccause as usize).copied().unwrap_or("Unknown");
            out!("Guru Meditation Error: Core {:2} panic'ed ({name}). Exception was unhandled.", job.core);
        }
        Reason::Pseudo(text) => {
            name = text;
            out!("Guru Meditation Error: Core {:2} panic'ed ({name}). ", job.core);
        }
        Reason::TaskWatchdog => name = "Task watchdog got triggered",
    }
    out!("\n");
    if is_panic {
        out!("{message}\n");
    } else if name == "Unhandled debug exception" {
        out!("Debug exception reason: Stack canary watchpoint triggered ({}) \n", task::running_name(job.core));
    } else if name == "IllegalInstruction" {
        let pc = (r.pc & !3).wrapping_sub(4);
        if (0x4200_0000..0x4400_0000).contains(&pc) {
            // SAFETY: mapped code, read as whole words.
            let word = |n: usize| unsafe { (pc as *const u32).add(n).read_volatile() };
            out!("Memory dump at 0x{pc:08x}: {:08x} {:08x} {:08x}\n", word(0), word(1), word(2));
        }
    }
    out!("\n");

    // As in ESP-IDF, not after a panic: the registers are only those of the panic itself.
    if !is_panic && !matches!(job.reason, Reason::TaskWatchdog) {
        print_registers(&r, job.core);
    }
    print_backtrace(&r);

    out!("\n\nELF file SHA256: {}\n\n", core::str::from_utf8(&system::elf_sha256()).unwrap_or(""));
    if DUMPING.swap(true, SeqCst) {
        out!("Re-entered core dump! Exception happened during core dump!\n");
    } else {
        coredump::write(&r, job.core, if is_panic { message } else { name });
    }
    if !system::has_reset_hint() {
        system::set_reset_hint(match job.reason {
            Reason::TaskWatchdog => ResetReason::TaskWdt,
            _ => ResetReason::Panic,
        });
    }
    out!("Rebooting...\n");
    time::delay_us(1000); // The last bytes leave the port.
    system::reset()
}
fn print_registers(r: &Registers, core: usize) {
    const NAMES: [&str; 24] = [
        "PC      ", "PS      ", "A0      ", "A1      ", "A2      ", "A3      ", "A4      ", "A5      ", "A6      ",
        "A7      ", "A8      ", "A9      ", "A10     ", "A11     ", "A12     ", "A13     ", "A14     ", "A15     ",
        "SAR     ", "EXCCAUSE", "EXCVADDR", "LBEG    ", "LEND    ", "LCOUNT  ",
    ];
    let [a0, a1, a2, a3, a4, a5, a6, a7, a8, a9, a10, a11, a12, a13, a14, a15] = r.a;
    let values = [
        r.pc, r.ps, a0, a1, a2, a3, a4, a5, a6, a7, a8, a9, a10, a11, a12, a13, a14, a15, r.sar, r.exccause,
        r.excvaddr, r.lbeg, r.lend, r.lcount,
    ];
    out!("Core {core:2} register dump:");
    for (n, (name, value)) in NAMES.iter().zip(values).enumerate() {
        out!("{}{name}: 0x{value:08x}  ", if n % 4 == 0 { "\n" } else { "" });
    }
    out!("\n");
}
fn print_backtrace(r: &Registers) {
    const INVALID_FETCH: u32 = 20;
    out!("\n\nBacktrace:");
    let good = backtrace((r.pc, r.a[1], r.a[0]), r.exccause == INVALID_FETCH, 100, &mut read_word, &mut |pc, sp| {
        out!(" 0x{pc:08x}:0x{sp:08x}")
    });
    out!("{}\n\n", if good { "" } else { " |<-CORRUPTED" });
}
