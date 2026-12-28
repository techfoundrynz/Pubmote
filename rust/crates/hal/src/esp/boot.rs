//! Starts the chip: clocks, heap, PSRAM, scheduler on both cores, and then the application task.
pub use super::panic::panicked;
use super::{code_ram, console, coredump, heap, idle as idle_count, sleep, system, task, timer, wdt};
use crate::{ConsolePort, Pool};
use core::mem::MaybeUninit;
use esp_hal::{
    clock::CpuClock,
    psram::{Psram, PsramConfig, PsramMode},
    system::Stack,
    timer::timg::TimerGroup,
};

/// What differs between boards.
#[derive(Clone, Copy)]
pub struct Config {
    pub log_port: ConsolePort,
    /// Octal PSRAM. The other kind is quad.
    pub octal_psram: bool,
    /// Run the code from PSRAM, see `code_ram`.
    pub code_in_psram: bool,
}

const TAG: &core::ffi::CStr = c"boot";

/// How soon the stack of an ended thread is free again.
const IDLE_PERIOD_MS: u32 = 50;
const CACHE_FREE: usize = 32 * 1024;

unsafe extern "C" {
    /// All internal RAM behind the statics. The bootloader ran in the last 64 KB of it, and the ROM code
    /// that starts core 1 has its stack there.
    static mut _pm_heap_start: u8;
    static mut _pm_heap_end: u8;
}
/// What the data cache leaves free of its RAM.
#[unsafe(link_section = ".dcache_reclaimed_uninit")]
static mut HEAP_CACHE: MaybeUninit<[u8; CACHE_FREE]> = MaybeUninit::uninit();
static mut CORE1_STACK: Stack<4096> = Stack::new();

/// Every interrupt saves the floating point registers, which is an error without this bit. Its value after a reset
/// is undefined, and `esp-hal` does not set it. Interrupts of QEMU need it.
fn enable_fpu() {
    // SAFETY: changes no register that the compiler knows.
    unsafe { core::arch::asm!("wsr.cpenable {0}", "rsync", in(reg) 1) }
}

/// Never returns. `main` runs as FreeRTOS' main task: priority 1, core 0, 8 KB stack.
pub fn start(config: Config, main: fn()) -> ! {
    enable_fpu();
    console::set_port(config.log_port);
    system::init_reset_reason();
    sleep::save_ext1_wakeup_status();
    let p = esp_hal::init(esp_hal::Config::default().with_cpu_clock(CpuClock::max()));
    system::init_brownout();
    // SAFETY: nothing else uses this memory, and this function runs once.
    unsafe { heap::add_region((&raw mut HEAP_CACHE).cast(), CACHE_FREE, Pool::Internal) };
    let mode = if config.octal_psram { PsramMode::OctalSpi } else { PsramMode::QuadSpi };
    let psram = Psram::new(p.PSRAM, PsramConfig { mode, ..Default::default() });
    let (start, mut size) = psram.raw_parts();
    if config.code_in_psram {
        // SAFETY: this is the whole PSRAM. Nothing uses it yet, and core 1 does not run yet.
        let code = unsafe { code_ram::move_to_psram(start, size) };
        size -= code;
        match code {
            0 => logw!(TAG, "PSRAM too small, the code stays in flash"),
            _ => logi!(TAG, "Instructions copied and mapped to SPIRAM, {} KB", code / 1024),
        }
    }
    if size > 0 {
        // SAFETY: the rest of PSRAM belongs to the heap. `psram` is never dropped.
        unsafe { heap::add_region(start, size, Pool::Psram) };
    }
    core::mem::forget(psram);

    esp_rtos::start_with_idle_hook(TimerGroup::new(p.TIMG0).timer0, idle_hook);
    task::set_running();
    // SAFETY: core 1 gets the stack, and nothing else uses it.
    let core1_stack = unsafe { &mut *(&raw mut CORE1_STACK) };
    esp_rtos::start_second_core(p.CPU_CTRL, core1_stack, || idle(c"IDLE1", || ()));
    // SAFETY: core 1 has left the ROM, so nothing uses this memory any more.
    unsafe {
        let start = &raw mut _pm_heap_start;
        heap::add_region(start, &raw mut _pm_heap_end as usize - start as usize, Pool::Internal);
    }
    timer::start();
    coredump::check_boot();
    let config = task::TaskConfig { name: c"main", stack: 8192, priority: 1, core: Some(0) };
    task::spawn(config, main).unwrap();
    wdt::start();
    idle(c"IDLE0", task::reap)
}

/// The scheduler enters this from the start each time a core has nothing to run, also between two rounds of
/// [`idle`].
#[esp_hal::ram]
extern "C" fn idle_hook() -> ! {
    idle_count::count();
    loop {
        esp_hal::interrupt::wait_for_interrupt();
    }
}

/// The context that starts a core has priority 0, like FreeRTOS' idle task, and has the same duties. The
/// task watchdog fires if it does not run for 5 s.
fn idle(name: &'static core::ffi::CStr, work: fn()) -> ! {
    task::set_name(name);
    wdt::start_core();
    let alive = task::Wdt::new(name);
    loop {
        idle_count::count();
        work();
        alive.feed();
        task::delay_ms(IDLE_PERIOD_MS);
    }
}
