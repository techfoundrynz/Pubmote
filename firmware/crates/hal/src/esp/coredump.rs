//! The core dump in the `coredump` partition, in ESP-IDF's format (see `coredump_format`).
use super::{flash_io, panic::registers, sync::Critical, system, task};
use crate::{
    CoredumpSummary, EspErr, EspResult,
    coredump_format::{self as format, BLOCK, Dump, Registers, Task, is_memory},
    early_crashes,
};
use core::{
    ffi::CStr,
    slice,
    sync::atomic::{AtomicBool, Ordering::Relaxed},
};
use esp_hal::{
    flash::{Config, Flash, MultiCoreStrategy},
    peripherals::FLASH,
};
use xtensa_lx_rt::exception::Context;

const TAG: &CStr = c"esp_core_dump_flash";
/// From `firmware/partitions.csv`. Fixed, because the panic handler must not search for it.
const START: u32 = 0xFF_0000;
const SIZE: u32 = 0x1_0000;
/// Not below the number of task slots.
const MAX_TASKS: usize = 40;

/// Crashes in a row before the end of the start, see [`early_crashes`].
#[esp_hal::ram(unstable(rtc_slow, persistent))]
static mut EARLY_CRASHES: u32 = 0;
static STARTED: AtomicBool = AtomicBool::new(false);
/// There was a whole core dump when the remote started.
static FOUND: AtomicBool = AtomicBool::new(false);

/// The start has ended well. A later crash writes a core dump in any case.
pub fn start_done() {
    STARTED.store(true, Relaxed);
    // SAFETY: an aligned word in RTC memory. Only this function, called once, and the panic handler use it.
    unsafe { (&raw mut EARLY_CRASHES).write_volatile(early_crashes::NONE) };
}
/// Whether to keep the core dump of the first of several starts in a row that crashed. Counts this crash.
fn keep_first() -> bool {
    if STARTED.load(Relaxed) {
        return false;
    }
    // SAFETY: as above, and nothing else runs any more.
    let crashes = unsafe {
        let word = &raw mut EARLY_CRASHES;
        let (next, crashes) = early_crashes::add(word.read_volatile());
        word.write_volatile(next);
        crashes
    };
    let keep = crashes > 1 && FOUND.load(Relaxed);
    if keep {
        logi!(TAG, "{crashes} starts in a row crashed. The core dump of the first one is kept");
    }
    keep
}

/// Reads a range of the partition.
fn read(offset: u32, out: &mut [u8]) -> EspResult {
    if offset + out.len() as u32 > SIZE {
        return Err(EspErr::INVALID_SIZE);
    }
    flash_io::read(START + offset, out)
}

/// Checks the stored core dump: `NOT_FOUND` when there is none, `INVALID_SIZE` or `INVALID_CRC` when it is
/// damaged.
pub fn image_check() -> EspResult {
    let result = format::check(SIZE, &mut read);
    match result {
        Ok(()) => logi!(TAG, "Core dump data checksum is correct"),
        Err(EspErr::INVALID_CRC) => loge!(TAG, "Core dump data check failed:"),
        Err(EspErr::INVALID_SIZE) => loge!(TAG, "Incorrect size of core dump image"),
        Err(_) => {}
    }
    result
}
/// Erases the partition and marks it empty, as ESP-IDF does.
pub fn image_erase() -> EspResult {
    for sector in 0..SIZE / 4096 {
        flash_io::erase_sector(START + sector * 4096)?;
    }
    flash_io::write(START, &[[0xff; 4], [0; 4], [0; 4], [0; 4]].concat())
}
/// The crashed task and its backtrace.
pub fn get_summary() -> EspResult<CoredumpSummary> {
    format::summary(SIZE, &mut read)
}
/// ESP-IDF tells at boot when there is a core dump.
pub(super) fn check_boot() {
    logi!(TAG, "Init core dump to flash");
    logi!(TAG, "Found partition 'coredump' @ {START:x} {SIZE} bytes");
    if image_check().is_ok()
        && let Ok(size) = format::size(SIZE, &mut read)
    {
        FOUND.store(true, Relaxed);
        logi!(TAG, "Found core dump {size} bytes in flash @ 0x{START:x}");
    }
}

struct Tasks {
    list: [Task<'static>; MAX_TASKS],
    count: usize,
}
const NO_TASK: Task = Task { id: 0, name: "", registers: Registers::ZERO, stack_end: 0 };
/// Too large for the stack of the panic handler.
static TASKS: Critical<Tasks> = Critical::new(Tasks { list: [NO_TASK; MAX_TASKS], count: 0 });

/// Writes a core dump. Only for the panic handler, with the other core stopped.
pub(super) fn write(crashed: &Registers, core: usize, details: &str) {
    if keep_first() {
        return;
    }
    logi!(TAG, "Save core dump to flash...");
    // SAFETY: nothing else uses the list.
    let tasks = unsafe { TASKS.after_crash() };
    tasks.count = 1;
    task::note_running(core);
    let running = task::running_thread(core);
    task::each_after_crash(|name, thread, [stack_start, mut stack_end]| {
        let name = name.to_str().unwrap_or("?");
        if thread == running {
            // The scheduler has its own stack. The end of another one would add everything between them.
            if !(stack_start.saturating_sub(4096)..stack_end).contains(&crashed.a[1]) {
                stack_end = 0;
            }
            tasks.list[0] = Task { id: thread, name, registers: *crashed, stack_end };
        } else if tasks.count < MAX_TASKS {
            // SAFETY: a thread of the scheduler starts with its saved registers.
            let saved = registers(unsafe { &*(thread as *const Context) });
            tasks.list[tasks.count] = Task { id: thread, name, registers: saved, stack_end };
            tasks.count += 1;
        }
    });
    let first = &mut tasks.list[0];
    if first.id == 0 {
        // An unknown thread, or before the scheduler: any address will do as its name.
        *first = Task { id: 0x3FC8_8000, name: "main", registers: *crashed, stack_end: 0 };
    }
    for task in &mut tasks.list[..tasks.count] {
        // Without a known end, 4 KB are more than enough for a backtrace.
        if task.stack_end == 0 {
            task.stack_end = (task.registers.a[1] & !15).saturating_add(4096).min(0x3FD0_0000);
        }
    }
    let hash = system::elf_sha256();
    let dump = Dump {
        tasks: &tasks.list[..tasks.count],
        chip_revision: {
            let revision = esp_hal::efuse::chip_revision();
            revision.major as u32 * 100 + revision.minor as u32
        },
        elf_sha256: str::from_utf8(&hash).unwrap_or(""),
        details,
        special: &[],
        in_isr: false,
    };
    let result = save(&dump);
    match result {
        Ok(_) => logi!(TAG, "Core dump has been saved to flash."),
        Err(error) => loge!(TAG, "Core dump write failed with error={}", error.0),
    }
}
fn save(dump: &Dump) -> EspResult<u32> {
    // A driver of its own: the crash may have happened while the other one was locked.
    // SAFETY: the other core is stopped, so nothing else uses the flash.
    let mut flash = unsafe {
        let config = Config::default().with_multi_core_strategy(MultiCoreStrategy::ignore());
        Flash::new(FLASH::steal(), config).map_err(|_| EspErr::FAIL)?
    };
    logi!(TAG, "Erase flash {SIZE} bytes @ 0x{START:x}");
    // SAFETY: nothing is mapped from this partition.
    unsafe { flash.erase(START, START + SIZE) }.map_err(|_| EspErr::FAIL)?;
    let mut read = |address: u32, out: &mut [u8]| {
        if is_memory(address) && is_memory(address + out.len() as u32 - 1) {
            // SAFETY: readable memory. It is only copied.
            out.copy_from_slice(unsafe { slice::from_raw_parts(address as *const u8, out.len()) });
        } else {
            out.fill(0);
        }
    };
    let mut store = |offset: u32, block: &[u8; BLOCK]| {
        let mut words = [0; BLOCK / 4];
        for (word, bytes) in words.iter_mut().zip(block.chunks_exact(4)) {
            *word = u32::from_le_bytes(bytes.try_into().unwrap());
        }
        // SAFETY: as above, and `format::write` stays below `SIZE`.
        unsafe { flash.write(START + offset, &words) }.map_err(|_| EspErr::FAIL)
    };
    format::write(dump, SIZE, &mut read, &mut store)
}
