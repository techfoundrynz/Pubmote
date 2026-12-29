//! What happens after a crash: ESP-IDF's register dump and backtrace, a core dump, and a restart.
//!
//! Every way to crash ends in [`handle`] with the registers of the crashed code: CPU exceptions, the
//! stack watchpoint, both watchdogs, and Rust panics, which cause an illegal instruction on purpose, as
//! `abort()` does in ESP-IDF.
use super::{console, coredump, log, system, task, time, wdt};
use crate::{
    ResetReason,
    coredump_format::{Registers, backtrace, is_memory, stack_overflow},
};
use core::{
    cell::UnsafeCell,
    fmt::{self, Write},
    mem::MaybeUninit,
    sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering::SeqCst},
};
use esp_hal::{
    peripherals::{EXTMEM, LPWR, RTC_TIMER},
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
    text: [u8; 384],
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
static MESSAGE: Shared<Message> = Shared(UnsafeCell::new(Message { text: [0; 384], len: 0 }));
static PANICKED: AtomicBool = AtomicBool::new(false);
type Stack = MaybeUninit<[u128; 384]>;
/// The crashed stack may be full, so the rest runs on this one.
static STACK: Shared<Stack> = Shared(UnsafeCell::new(MaybeUninit::uninit()));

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
// An exception inside the code that saves the registers for another one. This replaces the handler of `xtensa-lx-rt`,
// which calls Rust code with the EXCM bit still set. The CPU does not define function calls in that state, and each one
// can cause the next exception, until the stack is full. As ESP-IDF's `_xt_panic`, this one clears the bit, and takes the
// address from EPC1, where the first exception happened.
// With a bad stack pointer the handler itself fails as well. The second attempt uses `STACK` and leaves the registers
// of the callers alone.
core::arch::global_asm!(
    "
    .section .rwtext, \"ax\", @progbits
    .global __naked_double_exception
    .p2align 2
    .type __naked_double_exception, @function
__naked_double_exception:           // a0 is in EXCSAVE1
    wsr     a2, EXCSAVE6            // nothing returns from here, so nothing needs its old value
    movi    a0, {again}
    l32i    a2, a0, 0
    bnez    a2, 1f
    movi    a2, 1
    s32i    a2, a0, 0
    addmi   a0, a1, -256
    j       2f
1:
    rsr     a0, WINDOWBASE
    ssl     a0
    movi    a0, 1
    sll     a0, a0
    wsr     a0, WINDOWSTART
    rsync
    movi    a0, {stack} + {stack_size} - 64 - 256
2:
    s32i    a1, a0, 12              // the fields of `Context`
    mov     a1, a0
    l32i    a0, a1, 12
    s32e    a0, a1, -12             // for the backtrace, as is the word below
    rsr     a0, EPC1
    s32i    a0, a1, 0
    s32e    a0, a1, -16
    rsr     a0, PS
    s32i    a0, a1, 4
    rsr     a0, EXCSAVE1
    s32i    a0, a1, 8
    rsr     a0, EXCCAUSE
    s32i    a0, a1, 76
    rsr     a0, EXCVADDR
    s32i    a0, a1, 80
    rsr     a2, EXCSAVE6
    call0   save_context
    movi    a0, 0x40025             // window overflows on, user mode, interrupts off up to level 5
    wsr     a0, PS
    rsync
    l32i    a6, a1, 76
    mov     a7, a1
    call4   __double_exception
    .size __naked_double_exception, . - __naked_double_exception
    ",
    again = sym DOUBLE_EXCEPTION,
    stack = sym STACK,
    stack_size = const size_of::<Stack>(),
);
/// Not 0 once a core had such an exception.
static DOUBLE_EXCEPTION: AtomicU32 = AtomicU32::new(0);
const _: () = {
    use core::mem::offset_of;
    assert!(offset_of!(Context, PC) == 0 && offset_of!(Context, PS) == 4 && offset_of!(Context, A0) == 8);
    assert!(offset_of!(Context, A1) == 12 && offset_of!(Context, EXCCAUSE) == 76);
    assert!(offset_of!(Context, EXCVADDR) == 80 && size_of::<Context>() <= 256);
};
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
    caches_on();
    if ENTRIES[core].fetch_add(1, SeqCst) >= MAX_ENTRIES {
        console::write_polling(b"Panic handler entered multiple times. Abort panic handling. Rebooting ...\n");
        reset(core);
    }
    task::note_running(core);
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
/// A crash during a flash operation finds the caches off. The code and the constants behind this call need them.
#[esp_hal::ram]
fn caches_on() {
    unsafe extern "C" {
        fn Cache_Resume_ICache(autoload: u32);
        fn Cache_Resume_DCache(autoload: u32);
    }
    let cache = EXTMEM::regs();
    // SAFETY: the ROM functions run from ROM and only turn the caches on. Nothing changes the mapping any more.
    unsafe {
        if cache.dcache_ctrl().read().dcache_enable().bit_is_clear() {
            Cache_Resume_DCache(0);
        }
        if cache.icache_ctrl().read().icache_enable().bit_is_clear() {
            Cache_Resume_ICache(0);
        }
    }
}
#[esp_hal::ram]
fn stall(core: usize) {
    // These two values stop a core.
    set_stall(core, 0x21, 2);
}
#[esp_hal::ram]
fn set_stall(core: usize, c1: u8, c0: u8) {
    let rtc = LPWR::regs();
    // SAFETY: any value is valid.
    unsafe {
        if core == 0 {
            rtc.sw_cpu_stall().modify(|_, w| w.sw_stall_procpu_c1().bits(c1));
            rtc.options0().modify(|_, w| w.sw_stall_procpu_c0().bits(c0));
        } else {
            rtc.sw_cpu_stall().modify(|_, w| w.sw_stall_appcpu_c1().bits(c1));
            rtc.options0().modify(|_, w| w.sw_stall_appcpu_c0().bits(c0));
        }
    }
}
/// The reset keeps the registers of the RTC domain, so a stopped core 0 would not start again. The remote would stay
/// off until the watchdog resets that domain too, and forget why it restarted.
#[esp_hal::ram]
fn reset(core: usize) -> ! {
    set_stall(1 - core, 0, 0);
    console::wait_until_sent();
    system::reset()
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
    let mut r = registers(job.frame);
    let is_panic = PANICKED.load(SeqCst) && !REPORTING.swap(true, SeqCst);
    // SAFETY: nothing else uses the message any more.
    let message = unsafe { &mut *MESSAGE.0.get() };
    if is_panic
        && let Some((thread, saved)) = str::from_utf8(&message.text[..message.len]).ok().and_then(stack_overflow)
    {
        // The backtrace of the scheduler would tell nothing. The thread was interrupted near the calls that were too
        // deep. When the message is about another thread, which has ended, the address is not that of registers.
        let is_running = [0, thread].contains(&task::running_thread(job.core));
        if is_running && is_memory(saved) && is_memory(saved + size_of::<Context>() as u32) && saved % 16 == 0 {
            // SAFETY: readable memory, where the interrupt has just saved the registers.
            r = registers(unsafe { &*(saved as *const Context) });
        }
        let _ = write!(message, "\nThread: {}", task::name_after_crash(thread));
    }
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
    reset(job.core)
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
