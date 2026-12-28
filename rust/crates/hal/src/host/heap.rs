use crate::Pool;

pub fn free_size(pool: Pool) -> usize {
    if pool == Pool::Psram { 8 << 20 } else { 100 << 10 }
}
pub fn largest_block(pool: Pool) -> usize {
    free_size(pool) / 2
}
/// Lowest free size since boot.
pub fn minimum_free(pool: Pool) -> usize {
    free_size(pool)
}
/// A zeroed buffer in a chosen pool, freed on drop. `None` when out of memory.
pub struct Buffer(std::vec::Vec<u64>, usize);
impl Buffer {
    pub fn new(bytes: usize, _pool: Pool) -> Option<Buffer> {
        Some(Buffer(std::vec![0; bytes.div_ceil(8)], bytes))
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
