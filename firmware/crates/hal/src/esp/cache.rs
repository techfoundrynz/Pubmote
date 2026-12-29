//! Turns the caches off, for changes to how flash and PSRAM are mapped or read.
use super::sync::IPC;
use esp_hal::peripherals::EXTMEM;

unsafe extern "C" {
    fn Cache_Suspend_ICache() -> u32;
    fn Cache_Resume_ICache(autoload: u32);
    fn Cache_Suspend_DCache() -> u32;
    fn Cache_Resume_DCache(autoload: u32);
    fn Cache_WriteBack_All();
    fn Cache_Invalidate_ICache_All();
    fn Cache_Invalidate_DCache_All();
}

/// Runs `f` with both caches off.
///
/// # Safety
/// The caller and `f` must be in RAM and must not touch flash or PSRAM, also not for constants. Interrupts must be
/// off, and the other core must not run.
#[inline(always)]
pub(super) unsafe fn without_caches<R>(f: impl FnOnce() -> R) -> R {
    // SAFETY: promised by the caller. The ROM functions run from ROM.
    unsafe {
        // The functions return before the cache is idle. ESP-IDF patches them to wait.
        let code = Cache_Suspend_ICache();
        while EXTMEM::regs().cache_state().read().icache_state().bits() != 1 {}
        let data = Cache_Suspend_DCache();
        while EXTMEM::regs().cache_state().read().dcache_state().bits() != 1 {}
        let result = f();
        Cache_Resume_DCache(data);
        Cache_Resume_ICache(code);
        result
    }
}
/// Writes changes to PSRAM and empties both caches. Runs `f` with the caches off in between.
///
/// # Safety
/// As for [`without_caches`].
#[inline(always)]
pub(super) unsafe fn flush_and(f: impl FnOnce()) {
    // SAFETY: promised by the caller. After the write-back the caches hold only copies.
    unsafe {
        Cache_WriteBack_All();
        without_caches(|| {
            f();
            Cache_Invalidate_ICache_All();
            Cache_Invalidate_DCache_All();
        });
    }
}
/// After this, a read comes from the PSRAM chip and not from the cache. Only while one core runs.
pub(super) fn flush() {
    #[esp_hal::ram]
    fn in_ram() {
        // SAFETY: this function is in RAM, and `IPC` holds the interrupts off.
        unsafe { flush_and(|| ()) }
    }
    IPC.lock(in_ram);
}
