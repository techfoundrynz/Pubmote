//! Starts the chip: clocks, heap, PSRAM, scheduler on both cores, and then the application task.
use super::{heap, log, system, task, timer};
use crate::Pool;
use core::mem::MaybeUninit;
use esp_hal::{
    clock::CpuClock,
    psram::{Psram, PsramConfig, PsramMode},
    system::Stack,
    timer::timg::TimerGroup,
};

pub use super::log::Port;

/// What differs between boards.
#[derive(Clone, Copy)]
pub struct Config {
    pub log_port: Port,
    /// Octal PSRAM. The other kind is quad.
    pub octal_psram: bool,
}

const MAIN_HEAP: usize = 96 * 1024;
static mut HEAP_DRAM: MaybeUninit<[u8; MAIN_HEAP]> = MaybeUninit::uninit();
/// RAM of the bootloader, free after boot.
#[esp_hal::ram(reclaimed)]
static mut HEAP_BOOTLOADER: MaybeUninit<[u8; 64 * 1024]> = MaybeUninit::uninit();
static mut CORE1_STACK: Stack<4096> = Stack::new();

/// Never returns. `main` runs as FreeRTOS' main task: priority 1, core 0, 8 KB stack.
pub fn start(config: Config, main: fn()) -> ! {
    log::set_port(config.log_port);
    system::init_reset_reason();
    let p = esp_hal::init(esp_hal::Config::default().with_cpu_clock(CpuClock::max()));
    // SAFETY: nothing else uses these statics, and this function runs once.
    unsafe {
        heap::add_region((&raw mut HEAP_DRAM).cast(), MAIN_HEAP, Pool::Internal);
        heap::add_region((&raw mut HEAP_BOOTLOADER).cast(), 64 * 1024, Pool::Internal);
    }
    let mode = if config.octal_psram { PsramMode::OctalSpi } else { PsramMode::QuadSpi };
    let psram = Psram::new(p.PSRAM, PsramConfig { mode, ..Default::default() });
    let (start, size) = psram.raw_parts();
    if size > 0 {
        // SAFETY: the whole PSRAM belongs to the heap. `psram` is never dropped.
        unsafe { heap::add_region(start, size, Pool::Psram) };
    }
    core::mem::forget(psram);

    esp_rtos::start(TimerGroup::new(p.TIMG0).timer0);
    task::set_running();
    // SAFETY: core 1 gets the stack, and nothing else uses it.
    let core1_stack = unsafe { &mut *(&raw mut CORE1_STACK) };
    esp_rtos::start_second_core(p.CPU_CTRL, core1_stack, || {});
    timer::start();
    let config = task::TaskConfig { name: c"main", stack: 8192, priority: 1, core: Some(0) };
    task::spawn(config, main).unwrap();
    // This context has priority 0, like FreeRTOS' idle task, and has the same duty.
    loop {
        task::reap();
        task::delay_ms(10);
    }
}
