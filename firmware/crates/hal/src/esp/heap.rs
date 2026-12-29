//! The heap: internal RAM and PSRAM. Which one an allocation gets follows ESP-IDF, except that small blocks of
//! core 0 always get internal RAM.
use crate::{EspErr, EspResult, Pool, Radio};
use core::{
    alloc::{GlobalAlloc, Layout},
    ptr::null_mut,
    sync::atomic::{
        AtomicBool, AtomicPtr, AtomicU32, AtomicUsize,
        Ordering::{Relaxed, SeqCst},
    },
};
use esp_alloc::{HEAP, HeapRegion, MemoryCapability};
use esp_hal::system::Cpu;
use esp_radio_rtos_driver::timer::TimerHandle;

pub use super::psram::psram_tuning;
pub use crate::psram_timing::PsramTuning;

/// Up to this size internal RAM is tried first.
const ALWAYS_INTERNAL: usize = 512;
const PSRAM_ADDRESSES: core::ops::Range<usize> = 0x3C00_0000..0x3E00_0000;
/// Ordinary allocations leave this much for callers that
/// ask for internal or DMA memory, and for small blocks of core 0.
const RESERVE: usize = 32 * 1024;

/// Free bytes and their minimum since boot. Counted here, because `esp_alloc` would walk through all blocks
/// for each question.
struct Counter {
    free: AtomicUsize,
    minimum: AtomicUsize,
}
static INTERNAL: Counter = Counter { free: AtomicUsize::new(0), minimum: AtomicUsize::new(usize::MAX) };
static PSRAM: Counter = Counter { free: AtomicUsize::new(0), minimum: AtomicUsize::new(usize::MAX) };
impl Counter {
    fn free(&self) -> usize {
        self.free.load(Relaxed)
    }
    fn minimum(&self) -> usize {
        self.minimum.load(Relaxed).min(self.free())
    }
}
/// What a block takes from the heap: its header, and rounding to 16 bytes.
fn cost(layout: Layout) -> usize {
    (layout.size() + 8).next_multiple_of(16)
}
fn internal_free() -> usize {
    INTERNAL.free()
}
fn psram_free() -> usize {
    PSRAM.free()
}
/// Small blocks for core 0 that had to go to PSRAM.
static SMALL_IN_PSRAM: AtomicU32 = AtomicU32::new(0);
/// How many small blocks of core 0 went to PSRAM since boot, because internal RAM was full. Any other number than
/// 0 is a problem: such a block may hold a lock or a reference count, and those do not work in PSRAM.
pub fn small_blocks_in_psram() -> u32 {
    SMALL_IN_PSRAM.load(Relaxed)
}
/// The large blocks of the radio drivers. A driver stops the firmware when it does not get one of them, and with time
/// the free memory is split into smaller pieces. So a driver gets them before its start, and they are kept when it
/// stops, for the next start of any driver. Nothing is kept for a radio that was never used.
struct RadioBlock {
    block: AtomicPtr<u8>,
    size: AtomicUsize,
    lent: AtomicBool,
}
static RADIO_BLOCKS: [RadioBlock; 4] = [const {
    RadioBlock { block: AtomicPtr::new(null_mut()), size: AtomicUsize::new(0), lent: AtomicBool::new(false) }
}; 4];
/// Only a driver that starts may take them.
static RADIO_STARTS: AtomicBool = AtomicBool::new(false);
/// The thread for the timers of the Wi-Fi driver runs. It never ends.
static RADIO_TIMERS: AtomicBool = AtomicBool::new(false);
/// The smallest block that is kept. The other blocks of the drivers have up to 2.5 KB.
const RADIO_LEAST: usize = 4096;
/// With the header of the C allocator, and a little more.
const TIMER_STACK: usize = 8704;

impl Radio {
    /// Measured: 9364 bytes for the controller and 8600 for its thread, or 7064 for the thread of Wi-Fi and 4636 for
    /// its buffers. The largest one first.
    const fn blocks(self) -> [usize; 2] {
        match self {
            Radio::Bluetooth => [9472, 8704],
            Radio::Wifi => [7168, 4736],
        }
    }
    /// The blocks that no kept one can replace. All of them are looked up before the first one is added.
    fn missing(self) -> impl Iterator<Item = usize> {
        let mut used = [false; RADIO_BLOCKS.len()];
        let missing = self.blocks().map(|size| match smallest(size, |n| !used[n]) {
            Some(n) => {
                used[n] = true;
                0
            }
            None => size,
        });
        missing.into_iter().filter(|size| *size > 0)
    }
}
/// The smallest kept block for this size.
fn smallest(size: usize, usable: impl Fn(usize) -> bool) -> Option<usize> {
    let sizes = RADIO_BLOCKS.iter().map(|kept| kept.size.load(SeqCst)).enumerate();
    sizes.filter(|&(n, kept)| kept >= size && usable(n)).min_by_key(|&(_, kept)| kept).map(|(n, _)| n)
}
fn take_radio_block(layout: Layout) -> Option<*mut u8> {
    // The driver starts on core 0. The user interface on core 1 must not get a block.
    if !RADIO_STARTS.load(SeqCst) || layout.size() < RADIO_LEAST || layout.align() > 16 || Cpu::current() != Cpu::ProCpu
    {
        return None;
    }
    let kept = &RADIO_BLOCKS[smallest(layout.size(), |n| !RADIO_BLOCKS[n].lent.load(SeqCst))?];
    (!kept.lent.swap(true, SeqCst)).then(|| kept.block.load(SeqCst))
}
/// Returns false for any other block.
fn keep_radio_block(block: *mut u8) -> bool {
    let kept = RADIO_BLOCKS.iter().find(|kept| kept.block.load(SeqCst) == block);
    kept.inspect(|kept| kept.lent.store(false, SeqCst)).is_some()
}
/// Gets the large blocks that are not there yet.
fn get_radio_blocks(radio: Radio) -> EspResult {
    for size in radio.missing() {
        let empty = RADIO_BLOCKS.iter().find(|kept| kept.block.load(SeqCst).is_null()).ok_or(EspErr::NO_MEM)?;
        let block = Layout::from_size_align(size, 16).map_or(null_mut(), |layout| allocate(layout, Pool::Internal));
        if block.is_null() {
            return Err(EspErr::NO_MEM);
        }
        empty.block.store(block, SeqCst);
        empty.size.store(size, SeqCst);
    }
    Ok(())
}
/// Whether this radio could start now in place of the one that runs. `stack` is the size of a thread that must start
/// first, or 0.
pub fn radio_fits(radio: Radio, stack: usize) -> bool {
    /// For the other blocks of the driver, and for everything else that runs.
    const REST: usize = 24 * 1024;
    let timers = if radio == Radio::Wifi && !RADIO_TIMERS.load(SeqCst) { TIMER_STACK } else { 0 };
    // Gets everything at the same time. The blocks go back at the end.
    let mut blocks = [const { None }; 4];
    for (size, block) in [stack, timers].into_iter().filter(|size| *size > 0).chain(radio.missing()).zip(&mut blocks) {
        *block = Buffer::new(size, Pool::Internal);
        if block.is_none() {
            return false;
        }
    }
    internal_free() >= REST
}
/// Starts the thread for the timers of the Wi-Fi driver. The driver would start it with its first timer, and stop the
/// firmware without memory for it.
fn start_radio_timers() -> EspResult {
    unsafe extern "C" fn nothing(_: *mut core::ffi::c_void) {}
    if !RADIO_TIMERS.load(SeqCst) {
        if largest_block(Pool::Internal) < TIMER_STACK {
            return Err(EspErr::NO_MEM);
        }
        // SAFETY: the function uses no data.
        unsafe { TimerHandle::new(nothing, null_mut()) }.disarm();
        RADIO_TIMERS.store(true, SeqCst);
    }
    Ok(())
}
/// Runs the start function of a radio driver. Its locks are small blocks. If one of them would be in PSRAM, the
/// driver must not run, so its handle is dropped and the start fails.
pub(crate) fn start_driver<T>(radio: Radio, start: impl FnOnce() -> EspResult<T>) -> EspResult<T> {
    /// No start needs less than this, without the large blocks.
    const LEAST: usize = 16 * 1024;
    // The thread of the last driver may still be about to end.
    for _ in 0..100 {
        if !RADIO_BLOCKS.iter().any(|kept| kept.lent.load(SeqCst)) {
            break;
        }
        super::task::delay_ms(5);
    }
    if radio == Radio::Wifi {
        start_radio_timers()?;
    }
    get_radio_blocks(radio)?;
    if internal_free() < LEAST || largest_block(Pool::Internal) < RADIO_LEAST {
        return Err(EspErr::NO_MEM);
    }
    let before = small_blocks_in_psram();
    RADIO_STARTS.store(true, SeqCst);
    let driver = start();
    RADIO_STARTS.store(false, SeqCst);
    let driver = driver?;
    if small_blocks_in_psram() != before { Err(EspErr::NO_MEM) } else { Ok(driver) }
}
/// Whether compare-and-swap on a word in PSRAM gives the right results on one core. For information: ESP-IDF
/// does not use the instruction there. `None` without free PSRAM.
pub fn psram_atomics_work() -> Option<bool> {
    let word = Buffer::new(4, Pool::Psram)?;
    // SAFETY: the buffer is aligned, zeroed and lives longer than the reference.
    let word = unsafe { &*word.start.cast::<AtomicU32>() };
    let swapped = word.compare_exchange(0, 0x1234_5678, SeqCst, SeqCst) == Ok(0);
    let refused = word.compare_exchange(1, 2, SeqCst, SeqCst) == Err(0x1234_5678);
    let added = word.fetch_add(1, SeqCst) == 0x1234_5678;
    Some(swapped && refused && added && word.load(SeqCst) == 0x1234_5679)
}
unsafe fn take(capability: MemoryCapability, layout: Layout) -> *mut u8 {
    // SAFETY: the caller passes a layout with a size above zero.
    let block = unsafe { HEAP.alloc_caps(capability.into(), layout) };
    if !block.is_null() {
        let counter = if matches!(capability, MemoryCapability::Internal) { &INTERNAL } else { &PSRAM };
        let free = counter.free.fetch_sub(cost(layout), Relaxed) - cost(layout);
        counter.minimum.fetch_min(free, Relaxed);
    }
    block
}
/// Allocates without clearing. Null when out of memory.
pub(super) fn allocate(layout: Layout, pool: Pool) -> *mut u8 {
    if layout.size() == 0 {
        return null_mut();
    }
    // SAFETY: the size is not zero.
    unsafe {
        match pool {
            Pool::Internal | Pool::InternalDma => {
                take_radio_block(layout).unwrap_or_else(|| take(MemoryCapability::Internal, layout))
            }
            Pool::Psram => take(MemoryCapability::External, layout),
            // The radio driver, the control path and TLS run on core 0 and share small blocks with locks and
            // reference counts between tasks. Atomics do not work in PSRAM, so these may use the reserve.
            Pool::Default if layout.size() <= ALWAYS_INTERNAL && Cpu::current() == Cpu::ProCpu => {
                let mut block = take(MemoryCapability::Internal, layout);
                if block.is_null() {
                    block = take(MemoryCapability::External, layout);
                    if !block.is_null() {
                        SMALL_IN_PSRAM.fetch_add(1, Relaxed);
                    }
                }
                block
            }
            // Core 1 runs the user interface, which allocates the most. Only that core uses its reference counts.
            Pool::Default => {
                let internal = || {
                    if internal_free() < RESERVE + layout.size() {
                        return null_mut();
                    }
                    take(MemoryCapability::Internal, layout)
                };
                let small = layout.size() <= ALWAYS_INTERNAL;
                let mut block = if small { internal() } else { null_mut() };
                if block.is_null() {
                    block = take(MemoryCapability::External, layout);
                }
                if block.is_null() && !small {
                    block = internal();
                }
                block
            }
        }
    }
}
/// # Safety
/// `block` must come from [`allocate`] with the same layout.
pub(super) unsafe fn release(block: *mut u8, layout: Layout) {
    if block.is_null() || keep_radio_block(block) {
        return;
    }
    // SAFETY: promised by the caller.
    unsafe { HEAP.dealloc(block, layout) }
    let counter = if PSRAM_ADDRESSES.contains(&(block as usize)) { &PSRAM } else { &INTERNAL };
    counter.free.fetch_add(cost(layout), Relaxed);
}
/// # Safety
/// The memory must be unused, and it belongs to the heap from now on.
pub(super) unsafe fn add_region(start: *mut u8, size: usize, pool: Pool) {
    let (capability, counter) = match pool {
        Pool::Psram => (MemoryCapability::External, &PSRAM),
        _ => (MemoryCapability::Internal, &INTERNAL),
    };
    // SAFETY: promised by the caller.
    unsafe { HEAP.add_region(HeapRegion::new(start, size, capability.into())) }
    counter.free.fetch_add(size, Relaxed);
}

struct Policy;
#[global_allocator]
static GLOBAL: Policy = Policy;
// SAFETY: `esp_alloc` does the work; this only picks the region.
unsafe impl GlobalAlloc for Policy {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        allocate(layout, Pool::Default)
    }
    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        // SAFETY: promised by the caller.
        unsafe { release(block, layout) }
    }
}

/// The C allocator, for the radio libraries and Lua. The size is stored in front of each block.
mod c {
    use super::*;
    const HEADER: usize = 8;

    fn get(size: usize, pool: Pool) -> *mut u8 {
        let Some(total) = size.checked_add(HEADER) else { return null_mut() };
        let Ok(layout) = Layout::from_size_align(total, 8) else { return null_mut() };
        let block = allocate(layout, pool);
        if block.is_null() {
            return block;
        }
        // SAFETY: the block has room for the header.
        unsafe {
            block.cast::<usize>().write(total);
            block.add(HEADER)
        }
    }
    fn get_zeroed(count: usize, size: usize, pool: Pool) -> *mut u8 {
        let Some(total) = count.checked_mul(size) else { return null_mut() };
        let block = get(total, pool);
        if !block.is_null() {
            // SAFETY: the block has `total` bytes.
            unsafe { block.write_bytes(0, total) };
        }
        block
    }
    unsafe fn resize(block: *mut u8, size: usize, pool: Pool) -> *mut u8 {
        let new = get(size, pool);
        if !new.is_null() && !block.is_null() {
            // SAFETY: `block` comes from `get`, so its size is in front of it.
            unsafe {
                let old = block.sub(HEADER).cast::<usize>().read() - HEADER;
                new.copy_from_nonoverlapping(block, old.min(size));
                free(block);
            }
        }
        new
    }

    #[unsafe(no_mangle)]
    extern "C" fn malloc(size: usize) -> *mut u8 {
        get(size, Pool::Default)
    }
    #[unsafe(no_mangle)]
    extern "C" fn malloc_internal(size: usize) -> *mut u8 {
        get(size, Pool::Internal)
    }
    #[unsafe(no_mangle)]
    extern "C" fn calloc(count: u32, size: usize) -> *mut u8 {
        get_zeroed(count as usize, size, Pool::Default)
    }
    #[unsafe(no_mangle)]
    extern "C" fn calloc_internal(count: u32, size: usize) -> *mut u8 {
        get_zeroed(count as usize, size, Pool::Internal)
    }
    #[unsafe(no_mangle)]
    unsafe extern "C" fn realloc(block: *mut u8, size: usize) -> *mut u8 {
        // SAFETY: promised by the C caller.
        unsafe { resize(block, size, Pool::Default) }
    }
    #[unsafe(no_mangle)]
    unsafe extern "C" fn realloc_internal(block: *mut u8, size: usize) -> *mut u8 {
        // SAFETY: promised by the C caller.
        unsafe { resize(block, size, Pool::Internal) }
    }
    #[unsafe(no_mangle)]
    unsafe extern "C" fn free(block: *mut u8) {
        if !block.is_null() {
            // SAFETY: the block comes from `get`.
            unsafe {
                let start = block.sub(HEADER);
                let total = start.cast::<usize>().read();
                release(start, Layout::from_size_align_unchecked(total, 8));
            }
        }
    }
    #[unsafe(no_mangle)]
    unsafe extern "C" fn free_internal(block: *mut u8) {
        // SAFETY: promised by the C caller.
        unsafe { free(block) }
    }
    #[unsafe(no_mangle)]
    extern "C" fn get_free_internal_heap_size() -> usize {
        internal_free()
    }
}

pub fn free_size(pool: Pool) -> usize {
    match pool {
        Pool::Default => internal_free() + psram_free(),
        Pool::Internal | Pool::InternalDma => internal_free(),
        Pool::Psram => psram_free(),
    }
}
/// Largest block that can be allocated now. Found by trying, so do not call it often.
pub fn largest_block(pool: Pool) -> usize {
    let (mut low, mut high) = (0, free_size(pool) / 16);
    while low < high {
        let middle = (low + high).div_ceil(2);
        let layout = Layout::from_size_align(middle * 16, 4).unwrap();
        // SAFETY: the size is not zero, and a block is released at once.
        let fits = unsafe {
            let mut block = null_mut();
            if pool != Pool::Psram {
                block = HEAP.alloc_caps(MemoryCapability::Internal.into(), layout);
            }
            if block.is_null() && matches!(pool, Pool::Psram | Pool::Default) {
                block = HEAP.alloc_caps(MemoryCapability::External.into(), layout);
            }
            if !block.is_null() {
                HEAP.dealloc(block, layout);
            }
            !block.is_null()
        };
        if fits { low = middle } else { high = middle - 1 }
    }
    low * 16
}
/// Lowest free size since boot.
pub fn minimum_free(pool: Pool) -> usize {
    let (internal, psram) = (INTERNAL.minimum(), PSRAM.minimum());
    match pool {
        Pool::Default => internal + psram,
        Pool::Internal | Pool::InternalDma => internal,
        Pool::Psram => psram,
    }
}

/// Changes the size of a raw block, which is aligned to 8 bytes: a null block is
/// allocated, a new size of 0 frees. Null when out of memory; the old block stays
/// valid then.
///
/// # Safety
/// `block` is null or comes from this function with the size `old`.
pub unsafe fn resize(block: *mut u8, old: usize, new: usize, pool: Pool) -> *mut u8 {
    let Ok(layout) = Layout::from_size_align(new, 8) else { return null_mut() };
    let next = allocate(layout, pool);
    if !block.is_null() && (new == 0 || !next.is_null()) {
        // SAFETY: the caller promises the old size; both blocks are separate.
        unsafe {
            if new > 0 {
                next.copy_from_nonoverlapping(block, old.min(new));
            }
            release(block, Layout::from_size_align_unchecked(old, 8));
        }
    }
    next
}

/// A zeroed buffer in a chosen pool, freed on drop. `None` when out of memory.
pub struct Buffer {
    start: *mut u8,
    bytes: usize,
}
// SAFETY: the buffer owns its memory.
unsafe impl Send for Buffer {}
unsafe impl Sync for Buffer {}
impl Buffer {
    /// A cache line, so DMA and cache operations on one buffer never touch another.
    fn layout(bytes: usize) -> Option<Layout> {
        Layout::from_size_align(bytes.max(1).checked_next_multiple_of(64)?, 64).ok()
    }
    pub fn new(bytes: usize, pool: Pool) -> Option<Buffer> {
        let layout = Self::layout(bytes)?;
        let start = allocate(layout, pool);
        if start.is_null() {
            return None;
        }
        // SAFETY: the block has this size.
        unsafe { start.write_bytes(0, layout.size()) };
        Some(Buffer { start, bytes })
    }
}
impl Drop for Buffer {
    fn drop(&mut self) {
        // SAFETY: `new` allocated the block with this layout.
        unsafe { release(self.start, Self::layout(self.bytes).unwrap()) }
    }
}
impl core::ops::Deref for Buffer {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        // SAFETY: `start` has `bytes` initialized bytes.
        unsafe { core::slice::from_raw_parts(self.start, self.bytes) }
    }
}
impl core::ops::DerefMut for Buffer {
    fn deref_mut(&mut self) -> &mut [u8] {
        // SAFETY: as above, and `&mut self` makes the slice unique.
        unsafe { core::slice::from_raw_parts_mut(self.start, self.bytes) }
    }
}
