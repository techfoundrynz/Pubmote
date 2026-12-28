use crate::Pool;
use std::sync::Mutex;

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
