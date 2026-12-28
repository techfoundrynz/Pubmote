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
