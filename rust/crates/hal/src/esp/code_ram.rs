//! Runs the program code from PSRAM, as `CONFIG_SPIRAM_FETCH_INSTRUCTIONS` does. Octal PSRAM is about
//! four times as fast as DIO flash, which is most of the frame rate. esp-hal's `code-in-psram` option
//! does not support the ESP32-S3.
//!
//! The bootloader maps the code from flash. This copies the code to the end of PSRAM and points the same
//! virtual addresses to the copy, so the image does not change. Read-only data stays in flash, as in the
//! C++ firmware.
use super::sync::IPC;
use core::ptr;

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
    fn Cache_Suspend_ICache() -> u32;
    fn Cache_Resume_ICache(autoload: u32);
    fn Cache_Suspend_DCache() -> u32;
    fn Cache_Resume_DCache(autoload: u32);
    fn Cache_WriteBack_All();
    fn Cache_Invalidate_ICache_All();
    fn Cache_Invalidate_DCache_All();
}

/// Returns how much memory at the end of PSRAM the code takes now: whole pages, or 0 when PSRAM is too
/// small, and then the code keeps running from flash. ESP-IDF does not start in that case.
///
/// # Safety
/// `psram` must be the start of the mapped PSRAM of `size` bytes, and it must be unused. Only one core
/// may run.
pub(super) unsafe fn move_to_psram(psram: *mut u8, size: usize) -> usize {
    let first = (&raw const _rotext_reserved_start as usize - CODE_BUS) / PAGE;
    let end = &raw const _pm_text_end as usize - CODE_BUS;
    let pages = end.div_ceil(PAGE) - first;
    let code_size = pages * PAGE;
    if code_size > size || first + pages > LAST {
        return 0;
    }
    let target = size - code_size;
    // SAFETY: every page of the code is mapped, and the data bus sees it at the same offset. The target
    // is unused memory, promised by the caller.
    unsafe {
        let source = (DATA_BUS + first * PAGE) as *const u32;
        ptr::copy_nonoverlapping(source, psram.add(target).cast::<u32>(), code_size / 4);
        IPC.lock(|| switch(first, pages, (target / PAGE) as u32));
    }
    code_size
}

/// Must be in RAM and must not touch flash or PSRAM, because the caches are off.
///
/// # Safety
/// The PSRAM pages must hold a copy of what the entries map now, and interrupts must be off.
#[esp_hal::ram]
unsafe fn switch(first: usize, pages: usize, psram_page: u32) {
    // SAFETY: promised by the caller. The ROM functions run from ROM, and the stack is internal RAM.
    unsafe {
        Cache_WriteBack_All();
        let code = Cache_Suspend_ICache();
        let data = Cache_Suspend_DCache();
        let mut n = 0;
        while n < pages {
            MMU_TABLE.add(first + n).write_volatile((psram_page + n as u32) | IN_PSRAM);
            n += 1;
        }
        Cache_Invalidate_ICache_All();
        Cache_Invalidate_DCache_All();
        Cache_Resume_DCache(data);
        Cache_Resume_ICache(code);
    }
}
