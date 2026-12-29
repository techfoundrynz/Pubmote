//! Blocks, caches, tags and the global state of littlefs.
use super::{FsError, FsResult, ensure};
use pm_hal::nvs_flash::Flash;

pub const BLOCK_SIZE: u32 = 4096;
pub const CACHE_SIZE: u32 = 512;
/// Smallest read and smallest write.
pub const UNIT: u32 = 128;
/// No block.
pub const NULL: u32 = u32::MAX;
/// The data is in the directory entry, not in a block of its own.
pub const INLINE: u32 = u32::MAX - 1;

pub type Pair = [u32; 2];
pub const NULL_PAIR: Pair = [NULL; 2];
pub fn is_null(pair: Pair) -> bool {
    pair[0] == NULL || pair[1] == NULL
}
/// `lfs_pair_cmp() == 0`: one common block is enough, because the other one may have moved.
pub fn overlap(a: Pair, b: Pair) -> bool {
    a[0] == b[0] || a[1] == b[1] || a[0] == b[1] || a[1] == b[0]
}
/// `lfs_pair_issync`
pub fn same_blocks(a: Pair, b: Pair) -> bool {
    a == b || a == [b[1], b[0]]
}
pub fn words(bytes: [u8; 8]) -> [u32; 2] {
    let [a, b, c, d, e, f, g, h] = bytes;
    [u32::from_le_bytes([a, b, c, d]), u32::from_le_bytes([e, f, g, h])]
}
pub fn bytes(words: [u32; 2]) -> [u8; 8] {
    let ([a, b, c, d], [e, f, g, h]) = (words[0].to_le_bytes(), words[1].to_le_bytes());
    [a, b, c, d, e, f, g, h]
}
pub fn align_down(a: u32, unit: u32) -> u32 {
    a - a % unit
}
pub fn align_up(a: u32, unit: u32) -> u32 {
    align_down(a.wrapping_add(unit - 1), unit)
}
/// `lfs_crc`
pub fn crc(start: u32, data: &[u8]) -> u32 {
    #[rustfmt::skip]
    const TABLE: [u32; 16] = [
        0x00000000, 0x1db71064, 0x3b6e20c8, 0x26d930ac, 0x76dc4190, 0x6b6b51f4, 0x4db26158, 0x5005713c,
        0xedb88320, 0xf00f9344, 0xd6d6a3e8, 0xcb61b38c, 0x9b64c2b0, 0x86d3d2d4, 0xa00ae278, 0xbdbdf21c,
    ];
    data.iter().fold(start, |crc, byte| {
        let crc = (crc >> 4) ^ TABLE[((crc ^ *byte as u32) & 15) as usize];
        (crc >> 4) ^ TABLE[((crc ^ (*byte as u32 >> 4)) & 15) as usize]
    })
}

/// A tag: valid bit (0 = valid), 11 bit type, 10 bit file id (0x3ff = none), 10 bit size (0x3ff = deleted).
pub type Tag = u32;
pub mod kind {
    pub const REG: u32 = 0x001;
    pub const DIR: u32 = 0x002;
    pub const SPLICE: u32 = 0x400;
    pub const NAME: u32 = 0x000;
    pub const STRUCT: u32 = 0x200;
    pub const USER_ATTR: u32 = 0x300;
    pub const TAIL: u32 = 0x600;
    pub const CREATE: u32 = 0x401;
    pub const DELETE: u32 = 0x4ff;
    pub const SUPERBLOCK: u32 = 0x0ff;
    pub const DIR_STRUCT: u32 = 0x200;
    pub const INLINE_STRUCT: u32 = 0x201;
    pub const CTZ_STRUCT: u32 = 0x202;
    pub const SOFT_TAIL: u32 = 0x600;
    pub const MOVE_STATE: u32 = 0x7ff;
    pub const CCRC: u32 = 0x500;
    pub const FCRC: u32 = 0x5ff;
    // Only in RAM: where a commit takes its data from.
    pub const FROM_NOOP: u32 = 0x000;
    pub const FROM_MOVE: u32 = 0x101;
    pub const FROM_USER_ATTRS: u32 = 0x102;
}
/// Set in tags that are not valid. Tags read from the disk have it too while they are copied.
pub const INVALID: Tag = 0x8000_0000;
pub const NO_ID: u16 = 0x3ff;

pub const fn mk(kind: u32, id: u16, size: u32) -> Tag {
    (kind << 20) | ((id as u32) << 10) | size
}
pub const NOOP: Tag = mk(kind::FROM_NOOP, 0, 0);
pub fn mk_if(condition: bool, kind: u32, id: u16, size: u32) -> Tag {
    if condition { mk(kind, id, size) } else { NOOP }
}
/// What to add to a tag to change its id, with a wrapping addition.
pub fn id_step(by: i32) -> u32 {
    (by as u32) << 10
}
pub fn is_valid(tag: Tag) -> bool {
    tag & INVALID == 0
}
pub fn is_delete(tag: Tag) -> bool {
    tag & 0x3ff == 0x3ff
}
pub fn type1(tag: Tag) -> u32 {
    (tag & 0x7000_0000) >> 20
}
pub fn type2(tag: Tag) -> u32 {
    (tag & 0x7800_0000) >> 20
}
pub fn type3(tag: Tag) -> u32 {
    (tag & 0x7ff0_0000) >> 20
}
pub fn chunk(tag: Tag) -> u32 {
    (tag & 0x0ff0_0000) >> 20
}
/// How many ids a create or delete adds.
pub fn splice(tag: Tag) -> i32 {
    chunk(tag) as u8 as i8 as i32
}
pub fn tag_id(tag: Tag) -> u16 {
    ((tag & 0x000f_fc00) >> 10) as u16
}
pub fn tag_size(tag: Tag) -> u32 {
    tag & 0x3ff
}
/// Size on disk with the tag itself.
pub fn dsize(tag: Tag) -> u32 {
    4 + tag_size(tag.wrapping_add(is_delete(tag) as u32))
}

/// `lfs_gstate_t`: work that a power loss may have interrupted. It is stored as an XOR over all directories.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct Global {
    pub tag: Tag,
    pub pair: Pair,
}
impl Global {
    pub fn xor(self, b: Self) -> Self {
        Global { tag: self.tag ^ b.tag, pair: [self.pair[0] ^ b.pair[0], self.pair[1] ^ b.pair[1]] }
    }
    pub fn has_orphans(self) -> bool {
        tag_size(self.tag) != 0
    }
    pub fn orphans(self) -> u8 {
        (tag_size(self.tag) & 0x1ff) as u8
    }
    pub fn has_move(self) -> bool {
        type1(self.tag) != 0
    }
    pub fn has_move_here(self, pair: Pair) -> bool {
        self.has_move() && overlap(self.pair, pair)
    }
    pub fn needs_superblock(self) -> bool {
        tag_size(self.tag) >> 9 != 0
    }
    pub fn to_bytes(self) -> [u8; 12] {
        let mut out = [0; 12];
        out[..4].copy_from_slice(&self.tag.to_le_bytes());
        out[4..].copy_from_slice(&bytes(self.pair));
        out
    }
}

pub struct Cache {
    pub block: u32,
    pub off: u32,
    pub size: u32,
    pub data: [u8; CACHE_SIZE as usize],
}
impl Cache {
    pub const fn new() -> Self {
        Cache { block: NULL, off: 0, size: 0, data: [0xff; CACHE_SIZE as usize] }
    }
    /// `lfs_cache_drop`
    pub fn drop(&mut self) {
        self.block = NULL;
    }
    /// `lfs_cache_zero`: so old data never gets into the padding of a write.
    pub fn zero(&mut self) {
        self.data.fill(0xff);
        self.block = NULL;
    }
    /// Copies from the cache if it has the byte at `off`. Otherwise `Err` with the most that may be read from
    /// elsewhere before the cached range starts.
    pub fn take(&self, block: u32, off: u32, out: &mut [u8]) -> Result<u32, u32> {
        let len = out.len() as u32;
        if self.block != block || off >= self.off + self.size {
            return Err(len);
        }
        if off < self.off {
            return Err(len.min(self.off - off));
        }
        let n = len.min(self.size - (off - self.off));
        let start = (off - self.off) as usize;
        out[..n as usize].copy_from_slice(&self.data[start..start + n as usize]);
        Ok(n)
    }
}

pub struct Disk<F> {
    pub flash: F,
    /// 0 while it is not known yet.
    pub block_count: u32,
}
impl<F: Flash> Disk<F> {
    fn address(&self, block: u32, off: u32) -> FsResult<u32> {
        block.checked_mul(BLOCK_SIZE).and_then(|a| a.checked_add(off)).ok_or(FsError::IO)
    }
    fn raw_read(&mut self, block: u32, off: u32, data: &mut [u8]) -> FsResult {
        let address = self.address(block, off)?;
        self.flash.read(address, data).map_err(|_| FsError::IO)
    }

    /// `lfs_bd_read`. `hint` is how much the caller will want to read from here on.
    #[allow(clippy::too_many_arguments)]
    pub fn read(
        &mut self,
        pcache: Option<&Cache>,
        rcache: &mut Cache,
        hint: u32,
        block: u32,
        mut off: u32,
        mut data: &mut [u8],
    ) -> FsResult {
        if off.wrapping_add(data.len() as u32) > BLOCK_SIZE || self.block_count != 0 && block >= self.block_count {
            return Err(FsError::CORRUPT);
        }
        while !data.is_empty() {
            let mut n = data.len() as u32;
            // The write cache comes first, then the read cache.
            let cached = match pcache.map(|c| c.take(block, off, data)) {
                Some(Ok(n)) => Some(n),
                other => {
                    let before_pcache = other.and_then(Result::err).unwrap_or(n);
                    match rcache.take(block, off, &mut data[..before_pcache as usize]) {
                        Ok(n) => Some(n),
                        Err(before_rcache) => {
                            n = before_rcache;
                            None
                        }
                    }
                }
            };
            if let Some(n) = cached {
                off += n;
                data = &mut data[n as usize..];
                continue;
            }
            if data.len() as u32 >= hint && off.is_multiple_of(UNIT) && data.len() as u32 >= UNIT {
                // Without the cache.
                n = align_down(n, UNIT);
                self.raw_read(block, off, &mut data[..n as usize])?;
                off += n;
                data = &mut data[n as usize..];
                continue;
            }
            ensure!(self.block_count == 0 || block < self.block_count);
            rcache.block = block;
            rcache.off = align_down(off, UNIT);
            rcache.size =
                align_up(off.wrapping_add(hint), UNIT).min(BLOCK_SIZE).wrapping_sub(rcache.off).min(CACHE_SIZE);
            let result = self.raw_read(block, rcache.off, &mut rcache.data[..rcache.size as usize]);
            if result.is_err() {
                // The original keeps the half-read data here and would use it later.
                rcache.drop();
                return result;
            }
        }
        Ok(())
    }
    pub fn read_word(&mut self, rcache: &mut Cache, hint: u32, block: u32, off: u32) -> FsResult<[u8; 4]> {
        let mut data = [0; 4];
        self.read(None, rcache, hint, block, off, &mut data)?;
        Ok(data)
    }
    /// Runs `f` over 8 byte pieces of the disk.
    fn pieces(
        &mut self,
        rcache: &mut Cache,
        hint: u32,
        block: u32,
        off: u32,
        size: u32,
        mut f: impl FnMut(u32, &[u8]) -> bool,
    ) -> FsResult {
        let mut i = 0;
        while i < size {
            let mut data = [0; 8];
            let n = (size - i).min(8);
            let piece = &mut data[..n as usize];
            self.read(None, rcache, hint.wrapping_sub(i), block, off.wrapping_add(i), piece)?;
            if !f(i, piece) {
                break;
            }
            i += n;
        }
        Ok(())
    }
    /// `lfs_bd_cmp`: how the bytes on disk compare to `data`.
    pub fn compare(
        &mut self,
        rcache: &mut Cache,
        hint: u32,
        block: u32,
        off: u32,
        data: &[u8],
    ) -> FsResult<core::cmp::Ordering> {
        let mut order = core::cmp::Ordering::Equal;
        self.pieces(rcache, hint, block, off, data.len() as u32, |i, disk| {
            order = disk.cmp(&data[i as usize..][..disk.len()]);
            order.is_eq()
        })?;
        Ok(order)
    }
    /// `lfs_bd_crc`. After an error the sum has the pieces before it, which the forward CRC needs.
    #[allow(clippy::too_many_arguments)]
    pub fn sum(&mut self, rcache: &mut Cache, hint: u32, block: u32, off: u32, size: u32, sum: &mut u32) -> FsResult {
        self.pieces(rcache, hint, block, off, size, |_, disk| {
            *sum = crc(*sum, disk);
            true
        })
    }

    /// `lfs_bd_flush`: writes the write cache. With `validate` it reads the data back.
    pub fn flush(&mut self, pcache: &mut Cache, rcache: &mut Cache, validate: bool) -> FsResult {
        if pcache.block == NULL || pcache.block == INLINE {
            return Ok(());
        }
        ensure!(pcache.block < self.block_count);
        let size = align_up(pcache.size, UNIT);
        let address = self.address(pcache.block, pcache.off)?;
        let data = &pcache.data[..size as usize];
        self.flash.write(address, data).map_err(|_| FsError::IO)?;
        if validate {
            rcache.drop();
            if self.compare(rcache, size, pcache.block, pcache.off, data)?.is_ne() {
                return Err(FsError::CORRUPT);
            }
        }
        pcache.zero();
        Ok(())
    }
    /// `lfs_bd_sync`
    pub fn sync(&mut self, pcache: &mut Cache, rcache: &mut Cache) -> FsResult {
        rcache.drop();
        self.flush(pcache, rcache, false)
    }
    /// `lfs_bd_prog`: writes through the write cache.
    pub fn write(
        &mut self,
        pcache: &mut Cache,
        rcache: &mut Cache,
        validate: bool,
        block: u32,
        mut off: u32,
        mut data: &[u8],
    ) -> FsResult {
        ensure!(block == INLINE || block < self.block_count);
        ensure!(off.wrapping_add(data.len() as u32) <= BLOCK_SIZE);
        while !data.is_empty() {
            if block == pcache.block && off >= pcache.off && off < pcache.off + CACHE_SIZE {
                let start = off - pcache.off;
                let n = (data.len() as u32).min(CACHE_SIZE - start);
                pcache.data[start as usize..][..n as usize].copy_from_slice(&data[..n as usize]);
                data = &data[n as usize..];
                off += n;
                pcache.size = pcache.size.max(off - pcache.off);
                if pcache.size == CACHE_SIZE {
                    self.flush(pcache, rcache, validate)?;
                }
                continue;
            }
            // A full block or an explicit flush must have emptied the cache.
            ensure!(pcache.block == NULL);
            pcache.block = block;
            pcache.off = align_down(off, UNIT);
            pcache.size = 0;
        }
        Ok(())
    }
    /// `lfs_bd_erase`
    pub fn erase(&mut self, block: u32) -> FsResult {
        ensure!(block < self.block_count);
        let address = self.address(block, 0)?;
        self.flash.erase(address, BLOCK_SIZE).map_err(|_| FsError::IO)
    }
}
