//! Starts the chip: clocks, heap, PSRAM, scheduler on both cores, and then the application task.
pub use super::panic::panicked;
use super::{code_ram, console, coredump, heap, idle as idle_count, psram, sleep, system, task, timer, ulp, wdt};
use crate::{ConsolePort, Pool};
use core::mem::MaybeUninit;
use esp_hal::{clock::CpuClock, system::Stack, timer::timg::TimerGroup};

/// What differs between boards.
#[derive(Clone, Copy)]
pub struct Config {
    pub log_port: ConsolePort,
    /// Octal PSRAM. The other kind is quad.
    pub octal_psram: bool,
    /// 80 or 120. Only octal PSRAM can do 120.
    pub psram_mhz: u8,
    /// Run the code from PSRAM, see `code_ram`.
    pub code_in_psram: bool,
}

const TAG: &core::ffi::CStr = c"mmu_psram";

/// How soon the stack of an ended thread is free again.
const IDLE_PERIOD_MS: u32 = 50;
/// Room for the function that marks the unused stack.
const RED_ZONE: usize = 512;
const CACHE_FREE: usize = 32 * 1024;

unsafe extern "C" {
    /// All internal RAM behind the statics. The bootloader ran in the last 64 KB of it, and the ROM code
    /// that starts core 1 has its stack there.
    static mut _pm_heap_start: u8;
    static mut _pm_heap_end: u8;
    /// The low end of the stack of the boot context.
    static mut _stack_end_cpu0: u8;
}
/// What the data cache leaves free of its RAM.
#[unsafe(link_section = ".dcache_reclaimed_uninit")]
static mut HEAP_CACHE: MaybeUninit<[u8; CACHE_FREE]> = MaybeUninit::uninit();
static mut CORE1_STACK: Stack<4096> = Stack::new();

/// Every interrupt saves the floating point registers, which is an error without this bit. Its value after a reset
/// is undefined, and `esp-hal` does not set it.
#[inline(always)]
fn enable_fpu() {
    // SAFETY: changes no register that the compiler knows.
    unsafe { core::arch::asm!("wsr.cpenable {0}", "rsync", in(reg) 1) }
}
/// The linker gives this function the calls to `ets_set_appcpu_boot_addr` of the ROM, see `build.rs` of the
/// firmware. Core 1 makes such a call when it starts, right before `esp-hal` turns on its interrupts. That is the
/// only place where our code can run in time.
#[unsafe(no_mangle)]
#[esp_hal::ram]
extern "C" fn __wrap_ets_set_appcpu_boot_addr(address: u32) {
    unsafe extern "C" {
        fn __real_ets_set_appcpu_boot_addr(address: u32);
    }
    enable_fpu();
    // SAFETY: the caller asked for it.
    unsafe { __real_ets_set_appcpu_boot_addr(address) }
}

/// Never returns. `main` runs as FreeRTOS' main task: priority 1, core 0, 8 KB stack.
pub fn start(config: Config, main: fn()) -> ! {
    enable_fpu();
    let here = 0u32;
    // SAFETY: the stack below this function is not in use.
    unsafe {
        let end = &raw mut _stack_end_cpu0;
        task::watch_stack(c"IDLE0", end, (&raw const here) as usize - end as usize - RED_ZONE);
    }
    console::set_port(config.log_port);
    system::init_reset_reason();
    sleep::save_ext1_wakeup_status();
    ulp::stop_leftover();
    let p = esp_hal::init(esp_hal::Config::default().with_cpu_clock(CpuClock::max()));
    wdt::guard_boot();
    system::init_brownout();
    // SAFETY: nothing else uses this memory, and this function runs once.
    unsafe { heap::add_region((&raw mut HEAP_CACHE).cast(), CACHE_FREE, Pool::Internal) };
    let (start, mut size) = psram::start(p.PSRAM, config.octal_psram, config.psram_mhz);
    if size == 0 {
        // Internal RAM alone is too small, and the firmware would stop at a random later time. As ESP-IDF, but not as
        // a panic, which would write a core dump at every round.
        loge!(TAG, "No working PSRAM, restarting");
        esp_hal::delay::Delay::new().delay_millis(1000);
        system::restart();
    }
    if config.code_in_psram {
        // SAFETY: this is the whole PSRAM. Nothing uses it yet, and core 1 does not run yet.
        match unsafe { code_ram::move_to_psram(start, size) } {
            Ok(code) => {
                size -= code;
                logi!(TAG, "Instructions copied and mapped to SPIRAM, {} KB", code / 1024);
            }
            Err(error) => loge!(TAG, "The code stays in flash: {error:?}"),
        }
    }
    // SAFETY: the rest of PSRAM belongs to the heap.
    unsafe { heap::add_region(start, size, Pool::Psram) };

    esp_rtos::start_with_idle_hook(TimerGroup::new(p.TIMG0).timer0, idle_hook);
    task::set_running();
    // SAFETY: core 1 gets the stack, and nothing else uses it.
    #[allow(clippy::deref_addrof, reason = "a direct reference to a `static mut` is refused")]
    let core1_stack = unsafe { &mut *(&raw mut CORE1_STACK) };
    // SAFETY: nothing runs on this stack yet.
    unsafe { task::watch_stack(c"IDLE1", (&raw mut CORE1_STACK).cast(), size_of::<Stack<4096>>()) };
    esp_rtos::start_second_core(p.CPU_CTRL, core1_stack, || idle(c"IDLE1", || ()));
    // SAFETY: core 1 has left the ROM, so nothing uses this memory any more.
    unsafe {
        let start = &raw mut _pm_heap_start;
        heap::add_region(start, &raw mut _pm_heap_end as usize - start as usize, Pool::Internal);
    }
    timer::start();
    psram::follow_temperature();
    coredump::check_boot();
    let config = task::TaskConfig { name: c"main", stack: 8192, priority: 1, core: Some(0) };
    let main = move || {
        main();
        task::keep_stack_use();
    };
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
