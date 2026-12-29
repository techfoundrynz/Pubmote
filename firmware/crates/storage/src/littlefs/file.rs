//! Free blocks and file data. A small file lives in its directory entry. The blocks of a larger one form a list
//! from the end to the start, where every block also has pointers further back (a "CTZ skip list").
//!
//! Files are open for reading or for writing from the start or the end, and there is no seek. So the code of the
//! original for changes in the middle of a file is not here.
use super::{Core, FsError, FsResult, LOOKAHEAD_SIZE, Lfs, dir::*, disk::*, ensure, is_last, name_len};
use alloc::{boxed::Box, string::String};
use pm_hal::nvs_flash::Flash;

pub const FILE_MAX: u32 = i32::MAX as u32;
/// Attribute with the time of the last change, as `esp_littlefs` writes it.
pub const TIME: u8 = b't';

/// A window over the blocks: which ones are in use.
#[derive(Clone)]
pub struct Lookahead {
    pub start: u32,
    pub size: u32,
    pub next: u32,
    /// How many blocks may still be tried before the disk counts as full.
    pub checkpoint: u32,
    pub used: [u8; LOOKAHEAD_SIZE],
}

/// `lfs_file_t`, or a directory that has to follow changes during a longer operation.
pub struct Open {
    pub is_file: bool,
    pub id: u16,
    pub dir: Mdir,
    pub path: String,
    /// Last block, or first one while writing a new file.
    head: u32,
    size: u32,
    pub write: bool,
    append: bool,
    /// The directory entry is old.
    dirty: bool,
    /// Another handle changed the directory entry.
    dusty: bool,
    writing: bool,
    reading: bool,
    /// Writing failed. The old content stays.
    failed: bool,
    inline: bool,
    pos: u32,
    block: u32,
    off: u32,
    cache: Cache,
    pub time: i64,
}
impl Open {
    fn new(is_file: bool, id: u16, dir: Mdir) -> Box<Self> {
        Box::new(Open {
            is_file,
            id,
            dir,
            path: String::new(),
            head: 0,
            size: 0,
            write: false,
            append: false,
            dirty: false,
            dusty: false,
            writing: false,
            reading: false,
            failed: false,
            inline: false,
            pos: 0,
            block: 0,
            off: 0,
            cache: Cache::new(),
            time: 0,
        })
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Read,
    Write,
    Append,
}

/// `lfs_ctz_index`: the number of the block with this position, and the offset in it.
fn block_index(pos: u32) -> (u32, u32) {
    const B: u32 = BLOCK_SIZE - 8;
    let i = pos / B;
    if i == 0 {
        return (0, pos);
    }
    let i = pos.wrapping_sub(4 * ((i - 1).count_ones() + 2)) / B;
    (i, pos.wrapping_sub(B * i).wrapping_sub(4 * i.count_ones()))
}

impl<F: Flash> Core<F> {
    /// `lfs_ctz_find`: block and offset of a position.
    fn find_block(&mut self, cache: &mut Cache, mut head: u32, size: u32, pos: u32) -> FsResult<(u32, u32)> {
        if size == 0 {
            return Ok((NULL, 0));
        }
        let mut current = block_index(size - 1).0;
        let (target, off) = block_index(pos);
        while current > target {
            // The farthest pointer that does not go too far.
            let skip = (31 - (current - target).leading_zeros()).min(current.trailing_zeros());
            head = u32::from_le_bytes(self.disk.read_word(cache, 4, head, 4 * skip)?);
            current -= 1 << skip;
        }
        Ok((head, off))
    }
    /// `lfs_ctz_traverse`: calls `f` with all blocks of a file.
    fn blocks_of(&mut self, cache: Option<&Cache>, mut head: u32, size: u32, f: &mut dyn FnMut(u32)) -> FsResult {
        if size == 0 {
            return Ok(());
        }
        let mut index = block_index(size - 1).0;
        loop {
            f(head);
            if index == 0 {
                return Ok(());
            }
            // Even blocks also have a pointer to the block before the last one.
            let count = 2 - (index & 1);
            let mut data = [0; 8];
            self.disk.read(cache, &mut self.rcache, count * 4, head, 0, &mut data[..count as usize * 4])?;
            let heads = words(data);
            if count == 2 {
                f(heads[0]);
            }
            head = heads[count as usize - 1];
            index -= count;
        }
    }
}

impl<F: Flash> Lfs<F> {
    /// `lfs_alloc_ckpoint`: all blocks that were allocated so far can be found on the disk or in open files.
    pub fn checkpoint(&mut self) {
        self.lookahead.checkpoint = self.core.disk.block_count;
    }
    /// `lfs_alloc_drop`
    pub fn drop_lookahead(&mut self) {
        self.lookahead.size = 0;
        self.lookahead.next = 0;
        self.checkpoint();
    }
    /// `lfs_alloc_scan`
    fn scan(&mut self) -> FsResult {
        let count = self.core.disk.block_count;
        let mut window = Lookahead {
            start: self.lookahead.start.wrapping_add(self.lookahead.next) % count,
            size: (8 * LOOKAHEAD_SIZE as u32).min(self.lookahead.checkpoint),
            next: 0,
            checkpoint: self.lookahead.checkpoint,
            used: [0; LOOKAHEAD_SIZE],
        };
        let result = self.for_each_block(true, &mut |block| {
            // `lfs_alloc_lookahead`
            let off = block.wrapping_sub(window.start).wrapping_add(count) % count;
            if off < window.size {
                window.used[off as usize / 8] |= 1 << (off % 8);
            }
        });
        self.lookahead = window;
        if result.is_err() {
            self.drop_lookahead();
        }
        result
    }
    /// `lfs_alloc`: a free block. It is not erased yet.
    pub fn alloc(&mut self) -> FsResult<u32> {
        let count = self.core.disk.block_count;
        ensure!(count != 0);
        loop {
            let window = &mut self.lookahead;
            let mut found = None;
            while window.next < window.size {
                let is_free = window.used[window.next as usize / 8] & (1 << (window.next % 8)) == 0;
                if is_free {
                    if found.is_some() {
                        break;
                    }
                    found = Some(window.start.wrapping_add(window.next) % count);
                }
                // Go on to the next free block, so that the count of tried ones is right.
                window.next += 1;
                window.checkpoint = window.checkpoint.wrapping_sub(1);
            }
            if let Some(block) = found {
                return Ok(block);
            }
            if window.checkpoint == 0 {
                return Err(FsError::NO_SPACE);
            }
            self.scan()?;
        }
    }
    /// `lfs_fs_traverse`: calls `f` with all blocks in use, some of them more than once.
    fn for_each_block(&mut self, orphans: bool, f: &mut dyn FnMut(u32)) -> FsResult {
        let mut dir = Mdir::START;
        let mut tortoise = Tortoise::new();
        while !is_null(dir.tail) {
            tortoise.check(&dir)?;
            f(dir.tail[0]);
            f(dir.tail[1]);
            dir = self.core.fetch(dir.tail)?;
            for id in 0..dir.count {
                let mut data = [0; 8];
                let tag = match self.core.get(&dir, mk(0x700, NO_ID, 0), mk(kind::STRUCT, id, 8), &mut data) {
                    Ok(tag) => tag,
                    Err(FsError::NOT_FOUND) => continue,
                    Err(e) => return Err(e),
                };
                let [head, size] = words(data);
                if type3(tag) == kind::CTZ_STRUCT {
                    self.core.blocks_of(None, head, size, f)?;
                } else if orphans && type3(tag) == kind::DIR_STRUCT {
                    f(head);
                    f(size);
                }
            }
        }
        for open in self.open.iter().flatten().filter(|o| o.is_file && !o.inline) {
            if open.dirty || open.dusty {
                self.core.blocks_of(Some(&open.cache), open.head, open.size, f)?;
            }
            if open.writing {
                self.core.blocks_of(Some(&open.cache), open.block, open.pos, f)?;
            }
        }
        Ok(())
    }
    /// `lfs_fs_size`: number of blocks in use.
    pub fn size(&mut self) -> FsResult<u32> {
        let mut size = 0;
        self.for_each_block(false, &mut |_| size += 1)?;
        Ok(size)
    }

    fn insert(&mut self, open: Box<Open>) -> usize {
        let i = self.open.iter().position(|o| o.is_none()).unwrap_or(self.open.len());
        if i == self.open.len() {
            self.open.push(None);
        }
        self.open[i] = Some(open);
        i
    }
    /// Lets a directory follow the changes of a commit to another one.
    pub fn track(&mut self, dir: Mdir) -> usize {
        self.insert(Open::new(false, 0, dir))
    }
    /// Ends that and returns what became of the directory.
    pub fn untrack(&mut self, handle: usize, dir: Mdir) -> Mdir {
        self.open[handle].take().map_or(dir, |o| o.dir)
    }
    fn file(&mut self, i: usize) -> FsResult<&mut Open> {
        self.open.get_mut(i).and_then(|o| o.as_deref_mut()).ok_or(FsError::BAD_FILE)
    }

    /// `lfs_file_opencfg`
    pub fn open_file(&mut self, path: &[u8], mode: Mode) -> FsResult<usize> {
        if mode != Mode::Read {
            self.repair()?;
        }
        let (mut dir, mut name, mut id) = (Mdir::START, path, 0);
        let found = match self.core.find(&mut dir, &mut name, &mut id) {
            Ok(tag) => Some(tag),
            Err(FsError::NOT_FOUND) if is_last(name) => None,
            Err(e) => return Err(e),
        };
        let i = self.insert(Open::new(true, id, dir));
        let result = self.load_file(i, name, found, mode);
        if result.is_err() {
            // `lfs_file_close` of a file with an error.
            self.open[i] = None;
        }
        result.map(|_| i)
    }
    fn load_file(&mut self, i: usize, name: &[u8], found: Option<Tag>, mode: Mode) -> FsResult {
        let id = self.file(i)?.id;
        let mut tag = mk(kind::INLINE_STRUCT, 0, 0);
        match found {
            None => {
                if mode == Mode::Read {
                    return Err(FsError::NOT_FOUND);
                }
                let len = name_len(name);
                if name.len() > len {
                    return Err(FsError::NOT_DIR);
                }
                if len as u32 > self.name_max {
                    return Err(FsError::NAME_TOO_LONG);
                }
                let attrs = [
                    (mk(kind::CREATE, id, 0), Data::None),
                    (mk(kind::REG, id, len as u32), Data::Bytes(name)),
                    (mk(kind::INLINE_STRUCT, id, 0), Data::None),
                ];
                self.commit_file(i, &attrs)
                    .map_err(|e| if e == FsError::NO_SPACE { FsError::NAME_TOO_LONG } else { e })?;
            }
            Some(tag) if type3(tag) != kind::REG => return Err(FsError::IS_DIR),
            Some(_) if mode == Mode::Write => self.file(i)?.dirty = true,
            Some(_) => {
                let dir = self.file(i)?.dir;
                let mut data = [0; 8];
                tag = self.core.get(&dir, mk(0x700, NO_ID, 0), mk(kind::STRUCT, id, 8), &mut data)?;
                let open = self.file(i)?;
                [open.head, open.size] = words(data);
            }
        }
        // The commit may have moved the entry.
        let Open { dir, id, .. } = *self.file(i)?;
        let mut time = [0; 8];
        if mode == Mode::Read {
            match self.core.get(&dir, mk(0x7ff, NO_ID, 0), mk(kind::USER_ATTR + TIME as u32, id, 8), &mut time) {
                Ok(_) | Err(FsError::NOT_FOUND) => {}
                Err(e) => return Err(e),
            }
        } else if self.attr_max < 8 {
            return Err(FsError::NO_SPACE);
        }
        let mut data = None;
        if type3(tag) == kind::INLINE_STRUCT && tag_size(tag) > 0 {
            let mut inline = [0; CACHE_SIZE as usize];
            self.core.get(&dir, mk(0x700, NO_ID, 0), mk(kind::STRUCT, id, CACHE_SIZE), &mut inline)?;
            data = Some(inline);
        }
        let open = self.file(i)?;
        open.time = i64::from_le_bytes(time);
        open.write = mode != Mode::Read;
        open.append = mode == Mode::Append;
        open.dirty = open.write;
        if type3(tag) == kind::INLINE_STRUCT {
            open.inline = true;
            open.head = INLINE;
            open.size = tag_size(tag);
            (open.cache.block, open.cache.off, open.cache.size) = (INLINE, 0, CACHE_SIZE);
            if let Some(data) = data {
                open.cache.data = data;
            }
        }
        Ok(())
    }
    /// Commits a change of the directory entry of an open file.
    fn commit_file(&mut self, i: usize, attrs: &[Attr]) -> FsResult {
        // `orphaning_commit` updates the entry of the open file itself.
        let mut dir = self.file(i)?.dir;
        self.commit(&mut dir, Some(i), attrs)
    }
    /// `lfs_file_close`
    pub fn close_file(&mut self, i: usize) -> FsResult {
        let result = if self.file(i)?.failed { Ok(()) } else { self.sync_file(i) };
        self.open[i] = None;
        result
    }

    /// A new, erased block. Takes another one if the erase fails for a bad block.
    fn alloc_erased(&mut self) -> FsResult<u32> {
        loop {
            let block = self.alloc()?;
            match self.core.disk.erase(block) {
                Ok(()) => return Ok(block),
                Err(FsError::CORRUPT) => {}
                Err(e) => return Err(e),
            }
        }
    }
    /// `lfs_file_relocate`: copies the current block, or the inline data, to a new block.
    fn relocate_file(&mut self, i: usize) -> FsResult {
        loop {
            let block = self.alloc_erased()?;
            match self.copy_block(i, block) {
                Ok(()) => return Ok(()),
                Err(FsError::CORRUPT) => self.core.pcache.drop(),
                Err(e) => return Err(e),
            }
        }
    }
    fn copy_block(&mut self, i: usize, block: u32) -> FsResult {
        let Core { disk, rcache, pcache, .. } = &mut self.core;
        let open = self.open.get_mut(i).and_then(|o| o.as_deref_mut()).ok_or(FsError::BAD_FILE)?;
        for at in 0..open.off {
            let mut byte = [0];
            if open.inline {
                // Inline data is always complete in the cache.
                byte[0] = *open.cache.data.get(at as usize).ok_or(FsError::BROKEN)?;
            } else {
                disk.read(Some(&open.cache), rcache, open.off - at, open.block, at, &mut byte)?;
            }
            disk.write(pcache, rcache, true, block, at, &byte)?;
        }
        open.cache.data = pcache.data;
        (open.cache.block, open.cache.off, open.cache.size) = (pcache.block, pcache.off, pcache.size);
        pcache.zero();
        open.block = block;
        open.writing = true;
        Ok(())
    }
    /// `lfs_ctz_extend`: a new block at the end of a file. If the last one is not full, a copy of it.
    fn extend_file(&mut self, i: usize) -> FsResult {
        loop {
            let block = self.alloc_erased()?;
            match self.link_block(i, block) {
                Ok(off) => {
                    let open = self.file(i)?;
                    (open.block, open.off) = (block, off);
                    return Ok(());
                }
                Err(FsError::CORRUPT) => self.file(i)?.cache.drop(),
                Err(e) => return Err(e),
            }
        }
    }
    fn link_block(&mut self, i: usize, block: u32) -> FsResult<u32> {
        let Core { disk, rcache, .. } = &mut self.core;
        let open = self.open.get_mut(i).and_then(|o| o.as_deref_mut()).ok_or(FsError::BAD_FILE)?;
        let (head, size) = (open.block, open.pos);
        if size == 0 {
            return Ok(0);
        }
        let (index, last) = block_index(size - 1);
        let used = last + 1;
        if used != BLOCK_SIZE {
            for at in 0..used {
                let mut byte = [0];
                disk.read(None, rcache, used - at, head, at, &mut byte)?;
                disk.write(&mut open.cache, rcache, true, block, at, &byte)?;
            }
            return Ok(used);
        }
        // Pointers 1, 2, 4, .. blocks back.
        let skips = (index + 1).trailing_zeros() + 1;
        let mut target = head;
        for skip in 0..skips {
            disk.write(&mut open.cache, rcache, true, block, 4 * skip, &target.to_le_bytes())?;
            if skip != skips - 1 {
                target = u32::from_le_bytes(disk.read_word(rcache, 4, target, 4 * skip)?);
            }
        }
        Ok(4 * skips)
    }

    /// `lfs_file_flush`
    fn flush_file(&mut self, i: usize) -> FsResult {
        let open = self.file(i)?;
        if open.reading {
            if !open.inline {
                open.cache.drop();
            }
            open.reading = false;
        }
        if !open.writing {
            return Ok(());
        }
        // Without a seek the position never is before the old end of the file.
        ensure!(open.pos >= open.size || open.inline);
        if open.inline {
            open.pos = open.pos.max(open.size);
        } else {
            loop {
                let Core { disk, rcache, .. } = &mut self.core;
                let open = self.open.get_mut(i).and_then(|o| o.as_deref_mut()).ok_or(FsError::BAD_FILE)?;
                match disk.flush(&mut open.cache, rcache, true) {
                    Ok(()) => break,
                    Err(FsError::CORRUPT) => self.relocate_file(i)?,
                    Err(e) => return Err(e),
                }
            }
        }
        let open = self.file(i)?;
        open.head = open.block;
        open.size = open.pos;
        open.writing = false;
        open.dirty = true;
        Ok(())
    }
    /// `lfs_file_sync`: the new content replaces the old one in a single step.
    pub fn sync_file(&mut self, i: usize) -> FsResult {
        if let Err(e) = self.flush_file(i) {
            self.file(i)?.failed = true;
            return Err(e);
        }
        let open = self.file(i)?;
        if open.dirty && !is_null(open.dir.pair) {
            let (id, time, inline, size) = (open.id, [(TIME, open.time.to_le_bytes())], open.inline, open.size);
            // A copy, because the commit also looks at all open files.
            let (data, pointer) = (open.cache.data, bytes([open.head, open.size]));
            let content = if inline {
                ensure!(size <= CACHE_SIZE);
                (mk(kind::INLINE_STRUCT, id, size), Data::Bytes(&data[..size as usize]))
            } else {
                self.core.disk.sync(&mut self.core.pcache, &mut self.core.rcache)?;
                (mk(kind::CTZ_STRUCT, id, 8), Data::Bytes(&pointer))
            };
            let attrs = [content, (mk(kind::FROM_USER_ATTRS, id, 1), Data::UserAttrs(&time))];
            if let Err(e) = self.commit_file(i, &attrs) {
                self.file(i)?.failed = true;
                return Err(e);
            }
            self.file(i)?.dirty = false;
        }
        let Open { dir, id, .. } = *self.file(i)?;
        for other in self.open.iter_mut().flatten() {
            if other.is_file && overlap(other.dir.pair, dir.pair) && other.id == id {
                other.dusty = true;
            }
        }
        let open = self.file(i)?;
        open.failed = false;
        open.dusty = false;
        Ok(())
    }

    /// `lfs_file_read`: less than asked for at the end of the file.
    pub fn read_file(&mut self, i: usize, data: &mut [u8]) -> FsResult<usize> {
        let core = &mut self.core;
        let open = self.open.get_mut(i).and_then(|o| o.as_deref_mut()).ok_or(FsError::BAD_FILE)?;
        if open.write {
            return Err(FsError::BAD_FILE);
        }
        let total = (data.len() as u32).min(open.size.saturating_sub(open.pos));
        let mut data = &mut data[..total as usize];
        while !data.is_empty() {
            if !open.reading || open.off == BLOCK_SIZE {
                (open.block, open.off) = if open.inline {
                    (INLINE, open.pos)
                } else {
                    core.find_block(&mut open.cache, open.head, open.size, open.pos)?
                };
                open.reading = true;
            }
            let n = (data.len() as u32).min(BLOCK_SIZE.wrapping_sub(open.off));
            let (part, rest) = data.split_at_mut(n as usize);
            if open.inline {
                let (gmask, gtag) = (mk(0xfff, 0x1ff, 0), mk(kind::INLINE_STRUCT, open.id, 0));
                core.get_read(&open.dir, &mut open.cache, BLOCK_SIZE, gmask, gtag, open.off, part)?;
            } else {
                core.disk.read(None, &mut open.cache, BLOCK_SIZE, open.block, open.off, part)?;
            }
            open.pos += n;
            open.off += n;
            data = rest;
        }
        Ok(total as usize)
    }
    /// `lfs_file_write`: writes all of `data`.
    pub fn write_file(&mut self, i: usize, data: &[u8]) -> FsResult {
        let max = self.file_max;
        let open = self.file(i)?;
        if !open.write {
            return Err(FsError::BAD_FILE);
        }
        if open.append && open.pos < open.size {
            open.pos = open.size;
        }
        if open.pos.saturating_add(data.len() as u32) > max {
            return Err(FsError::TOO_BIG);
        }
        let result = self.write_data(i, data);
        let open = self.file(i)?;
        open.failed = result.is_err();
        if result.is_ok() {
            open.dusty = false;
        }
        result
    }
    /// `lfs_file_flushedwrite`
    fn write_data(&mut self, i: usize, mut data: &[u8]) -> FsResult {
        let inline_max = self.inline_max;
        let open = self.file(i)?;
        if open.inline && (open.pos + data.len() as u32).max(open.size) > inline_max {
            // `lfs_file_outline`: too long for the directory entry now.
            open.off = open.pos;
            self.checkpoint();
            self.relocate_file(i)?;
            self.file(i)?.inline = false;
        }
        while !data.is_empty() {
            let open = self.open.get_mut(i).and_then(|o| o.as_deref_mut()).ok_or(FsError::BAD_FILE)?;
            if !open.writing || open.off == BLOCK_SIZE {
                if open.inline {
                    open.block = INLINE;
                    open.off = open.pos;
                } else {
                    if !open.writing && open.pos > 0 {
                        // The block to go on from.
                        let (head, size, last) = (open.head, open.size, open.pos - 1);
                        open.block = self.core.find_block(&mut open.cache, head, size, last)?.0;
                        open.cache.zero();
                    }
                    self.checkpoint();
                    self.extend_file(i)?;
                }
                self.file(i)?.writing = true;
            }
            let n = loop {
                let Core { disk, rcache, .. } = &mut self.core;
                let open = self.open.get_mut(i).and_then(|o| o.as_deref_mut()).ok_or(FsError::BAD_FILE)?;
                let n = (data.len() as u32).min(BLOCK_SIZE.wrapping_sub(open.off));
                match disk.write(&mut open.cache, rcache, true, open.block, open.off, &data[..n as usize]) {
                    Ok(()) => break n,
                    Err(FsError::CORRUPT) => self.relocate_file(i)?,
                    Err(e) => return Err(e),
                }
            };
            let open = self.file(i)?;
            open.pos += n;
            open.off += n;
            data = &data[n as usize..];
            self.checkpoint();
        }
        Ok(())
    }
}
