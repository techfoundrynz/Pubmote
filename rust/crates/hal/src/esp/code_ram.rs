//! Runs the program code from PSRAM, as `CONFIG_SPIRAM_FETCH_INSTRUCTIONS` does. Octal PSRAM is about
//! four times as fast as DIO flash, which is most of the frame rate. esp-hal's `code-in-psram` option
//! does not support the ESP32-S3.
//!
//! The bootloader maps the code from flash. This copies the code to the end of PSRAM and points the same
//! virtual addresses to the copy, so the image does not change. Read-only data stays in flash, as in the
//! C++ firmware.
use super::{
    cache::{flush, flush_and},
    sync::IPC,
};
use core::{
    slice,
    sync::atomic::{AtomicBool, Ordering::Relaxed},
};

const PAGE: usize = 0x1_0000;
/// The flash cache's page table, shared by the instruction and data buses.
const MMU_TABLE: *mut u32 = 0x600c_5000 as *mut u32;
const ENTRIES: usize = 512;
/// The last entry belongs to the bootloader support code.
const LAST: usize = ENTRIES - 1;
const IN_PSRAM: u32 = 1 << 15;
const CODE_BUS: usize = 0x4200_0000;
const DATA_BUS: usize = 0x3c00_0000;

unsafe extern "C" {
    static _rotext_reserved_start: u8;
    static _pm_text_end: u8;
}

static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Whether the code runs from PSRAM.
pub(super) fn active() -> bool {
    ACTIVE.load(Relaxed)
}
/// The code as the processor reads it now, through the data bus.
pub(super) fn code() -> &'static [u8] {
    let start = &raw const _rotext_reserved_start as usize - CODE_BUS;
    let end = &raw const _pm_text_end as usize - CODE_BUS;
    // SAFETY: the code is mapped for good, and nothing changes it.
    unsafe { slice::from_raw_parts((DATA_BUS + start) as *const u8, end - start) }
}

#[derive(PartialEq, Eq, Debug)]
pub(super) enum Error {
    /// ESP-IDF does not start in that case.
    TooSmall,
    /// The copy in PSRAM differs from the flash.
    BadCopy,
}

/// Detects changed words and a changed order.
#[derive(Default, PartialEq, Eq)]
struct Sum(u32, u32);
impl Sum {
    fn add(&mut self, word: u32) {
        self.0 = self.0.wrapping_add(word);
        self.1 = self.1.wrapping_add(self.0);
    }
}

/// Returns how much memory at the end of PSRAM the code takes now, in whole pages. After an error the code
/// keeps running from flash.
///
/// # Safety
/// `psram` must be the start of the mapped PSRAM of `size` bytes, and it must be unused. Only one core
/// may run.
pub(super) unsafe fn move_to_psram(psram: *mut u8, size: usize) -> Result<usize, Error> {
    let first = (&raw const _rotext_reserved_start as usize - CODE_BUS) / PAGE;
    let end = &raw const _pm_text_end as usize - CODE_BUS;
    let pages = end.div_ceil(PAGE) - first;
    let code_size = pages * PAGE;
    if code_size > size || first + pages > LAST {
        return Err(Error::TooSmall);
    }
    let target = size - code_size;
    // SAFETY: every page of the code is mapped, and the data bus sees it at the same offset. The target
    // is unused memory, promised by the caller.
    let (source, copy) = unsafe {
        let source = (DATA_BUS + first * PAGE) as *const u32;
        (slice::from_raw_parts(source, code_size / 4), psram.add(target).cast::<u32>())
    };
    let (mut read, mut written) = (Sum::default(), Sum::default());
    for (n, word) in source.iter().enumerate() {
        read.add(*word);
        // SAFETY: inside the target.
        unsafe { copy.add(n).write(*word) };
    }
    // Reads the copy back from the chip. Reading the flash again would take longer than the whole copy.
    flush();
    for n in 0..source.len() {
        // SAFETY: as above.
        written.add(unsafe { copy.add(n).read() });
    }
    if read != written {
        return Err(Error::BadCopy);
    }
    // SAFETY: the pages hold a copy of the code.
    IPC.lock(|| unsafe { switch(first, pages, (target / PAGE) as u32) });
    ACTIVE.store(true, Relaxed);
    Ok(code_size)
}

/// Must be in RAM and must not touch flash or PSRAM, because the caches are off.
///
/// # Safety
/// The PSRAM pages must hold a copy of what the entries map now, and interrupts must be off.
#[esp_hal::ram]
unsafe fn switch(first: usize, pages: usize, psram_page: u32) {
    // SAFETY: promised by the caller, and the stack is internal RAM.
    unsafe {
        flush_and(|| {
            let mut n = 0;
            while n < pages {
                MMU_TABLE.add(first + n).write_volatile((psram_page + n as u32) | IN_PSRAM);
                n += 1;
            }
        });
    }
}
