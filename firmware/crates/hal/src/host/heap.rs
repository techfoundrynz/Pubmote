use crate::Pool;
use std::sync::Mutex;

pub use crate::psram_timing::PsramTuning;

#[derive(Clone, Copy)]
struct State {
    free: usize,
    largest: usize,
    fail: bool,
}
const PSRAM: State = State { free: 8 << 20, largest: 4 << 20, fail: false };
const INTERNAL: State = State { free: 100 << 10, largest: 50 << 10, fail: false };
static POOLS: Mutex<[State; 2]> = Mutex::new([INTERNAL, PSRAM]);

fn state(pool: Pool) -> State {
    POOLS.lock().unwrap()[(pool == Pool::Psram) as usize]
}
pub fn free_size(pool: Pool) -> usize {
    state(pool).free
}
pub fn largest_block(pool: Pool) -> usize {
    state(pool).largest
}
/// Lowest free size since boot.
pub fn minimum_free(pool: Pool) -> usize {
    free_size(pool)
}
/// Small blocks of core 0 that had to go to PSRAM.
pub fn small_blocks_in_psram() -> u32 {
    0
}
/// Whether this radio could start now in place of the one that runs.
pub fn radio_fits(_radio: crate::Radio, stack: usize) -> bool {
    let internal = state(Pool::Internal);
    internal.largest >= stack.max(10 * 1024) && internal.free >= 48 * 1024
}
/// Whether compare-and-swap works in PSRAM. The host has none.
pub fn psram_atomics_work() -> Option<bool> {
    None
}
/// How octal PSRAM reads its data. `None` for quad PSRAM, and on the host.
pub fn psram_tuning() -> Option<PsramTuning> {
    None
}
/// A zeroed buffer in a chosen pool, freed on drop. `None` when out of memory.
pub struct Buffer(std::vec::Vec<u64>, usize);
impl Buffer {
    pub fn new(bytes: usize, pool: Pool) -> Option<Buffer> {
        (!state(pool).fail).then(|| Buffer(std::vec![0; bytes.div_ceil(8)], bytes))
    }
}
impl core::ops::Deref for Buffer {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        // SAFETY: the vector holds at least `1` bytes, all initialized.
        unsafe { core::slice::from_raw_parts(self.0.as_ptr().cast(), self.1) }
    }
}
impl core::ops::DerefMut for Buffer {
    fn deref_mut(&mut self) -> &mut [u8] {
        // SAFETY: as above, and `&mut self` makes the slice unique.
        unsafe { core::slice::from_raw_parts_mut(self.0.as_mut_ptr().cast(), self.1) }
    }
}

/// Changes the size of a raw block, which is aligned to 8 bytes: a null block is
/// allocated, a new size of 0 frees. Null when out of memory; the old block stays
/// valid then.
///
/// # Safety
/// `block` is null or comes from this function with the size `old`.
pub unsafe fn resize(block: *mut u8, old: usize, new: usize, _pool: Pool) -> *mut u8 {
    use std::alloc::{Layout, alloc, dealloc, realloc};
    let layout = |size| Layout::from_size_align(size, 8).unwrap();
    // SAFETY: the sizes are not zero, and the caller promises that `old` is right.
    unsafe {
        match (block.is_null(), new) {
            (true, 0) => core::ptr::null_mut(),
            (true, _) => alloc(layout(new)),
            (false, 0) => {
                dealloc(block, layout(old));
                core::ptr::null_mut()
            }
            (false, _) => realloc(block, layout(old), new),
        }
    }
}
pub mod fake {
    use super::*;
    pub fn reset() {
        *POOLS.lock().unwrap() = [INTERNAL, PSRAM];
    }
    fn change(pool: Pool, f: impl FnOnce(&mut State)) {
        f(&mut POOLS.lock().unwrap()[(pool == Pool::Psram) as usize]);
    }
    /// What the size queries report. Does not limit [`Buffer`].
    pub fn set_sizes(pool: Pool, free: usize, largest: usize) {
        change(pool, |s| (s.free, s.largest) = (free, largest));
    }
    /// Makes every new [`Buffer`] from this pool fail.
    pub fn fail(pool: Pool, fail: bool) {
        change(pool, |s| s.fail = fail);
    }
}
