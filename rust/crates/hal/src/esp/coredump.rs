//! The core dump in the `coredump` partition, in ESP-IDF's format (see `coredump_format`).
use super::{panic::registers, sync::Critical, system, task};
use crate::{
    CoredumpSummary, EspErr, EspResult,
    coredump_format::{self as format, BLOCK, Dump, Registers, Task, is_memory},
};
use core::{ffi::CStr, slice};
use esp_hal::{
    Blocking,
    flash::{Config, Flash, MultiCoreStrategy},
    peripherals::FLASH,
};
use xtensa_lx_rt::exception::Context;

const TAG: &CStr = c"esp_core_dump_flash";
/// From `firmware/partitions_16MB.csv`. Fixed, because the panic handler must not search for it.
const START: u32 = 0xFF_0000;
const SIZE: u32 = 0x1_0000;
/// `CONFIG_ESP_COREDUMP_MAX_TASKS_NUM` is 64, but there are fewer slots.
const MAX_TASKS: usize = 40;

fn flash(strategy: MultiCoreStrategy) -> EspResult<Flash<'static, Blocking>> {
    // SAFETY: each operation of the driver is complete in itself, so a second driver does no harm.
    let port = unsafe { FLASH::steal() };
    Flash::new(port, Config::default().with_multi_core_strategy(strategy)).map_err(|_| EspErr::FAIL)
}
/// Reads any range of the partition through word-aligned blocks.
fn read(flash: &mut Flash<Blocking>, mut offset: u32, mut out: &mut [u8]) -> EspResult {
    if offset + out.len() as u32 > SIZE {
        return Err(EspErr::INVALID_SIZE);
    }
    while !out.is_empty() {
        let mut words = [0u32; 65];
        let skip = offset as usize % 4;
        let count = out.len().min(256);
        let used = &mut words[..(skip + count).div_ceil(4)];
        flash.read(START + offset - skip as u32, used).map_err(|_| EspErr::FAIL)?;
        let bytes = words.iter().flat_map(|w| w.to_le_bytes()).skip(skip);
        for (to, from) in out[..count].iter_mut().zip(bytes) {
            *to = from;
        }
        offset += count as u32;
        out = &mut out[count..];
    }
    Ok(())
}

fn erase(flash: &mut Flash<Blocking>) -> EspResult {
    // SAFETY: nothing is mapped from this partition.
    unsafe { flash.erase(START, START + SIZE) }.map_err(|_| EspErr::FAIL)
}
fn write_words(flash: &mut Flash<Blocking>, offset: u32, words: &[u32]) -> EspResult {
    // SAFETY: as above. All callers stay inside the partition.
    unsafe { flash.write(START + offset, words) }.map_err(|_| EspErr::FAIL)
}

/// Checks the stored core dump: `NOT_FOUND` when there is none, `INVALID_SIZE` or `INVALID_CRC` when it is
/// damaged.
pub fn image_check() -> EspResult {
    let mut flash = flash(MultiCoreStrategy::AutoPark)?;
    let result = format::check(SIZE, &mut |offset, out| read(&mut flash, offset, out));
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
    let mut flash = flash(MultiCoreStrategy::AutoPark)?;
    erase(&mut flash)?;
    write_words(&mut flash, 0, &[u32::MAX, 0, 0, 0])
}
/// The crashed task and its backtrace.
pub fn get_summary() -> EspResult<CoredumpSummary> {
    let mut flash = flash(MultiCoreStrategy::AutoPark)?;
    format::summary(SIZE, &mut |offset, out| read(&mut flash, offset, out))
}
/// ESP-IDF tells at boot when there is a core dump.
pub(super) fn check_boot() {
    logi!(TAG, "Init core dump to flash");
    logi!(TAG, "Found partition 'coredump' @ {START:x} {SIZE} bytes");
    if image_check().is_ok()
        && let Ok(mut flash) = flash(MultiCoreStrategy::AutoPark)
        && let Ok(size) = format::size(SIZE, &mut |offset, out| read(&mut flash, offset, out))
    {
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
    logi!(TAG, "Save core dump to flash...");
    // SAFETY: nothing else uses the list.
    let tasks = unsafe { TASKS.after_crash() };
    tasks.count = 1;
    task::note_running(core);
    let running = task::running_thread(core);
    task::each_after_crash(|name, thread, stack_end| {
        let name = name.to_str().unwrap_or("?");
        if thread == running {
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
    // SAFETY: the other core is stopped.
    let mut flash = flash(unsafe { MultiCoreStrategy::ignore() })?;
    logi!(TAG, "Erase flash {SIZE} bytes @ 0x{START:x}");
    erase(&mut flash)?;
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
        write_words(&mut flash, offset, &words)
    };
    format::write(dump, SIZE, &mut read, &mut store)
}
