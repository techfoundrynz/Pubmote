//! littlefs 2.11 (disk version 2.1) on any [`Flash`], with the parameters of `esp_littlefs` in firmware up to 0.12.
//! So a remote keeps its files when the firmware changes, in both directions.
//!
//! The code follows the original C library, but without `unsafe`. It gives the same bytes in flash and the same
//! errors for the same calls: see `tests/fs.rs`. `LICENSE.md` is the licence of the original. What the remote does
//! not use is not here: seek, truncate, read and write in one handle, and the grow, shrink and migrate functions.
//!
//! Where the original stops the firmware with a failed assertion, which only a damaged file system can cause,
//! this returns [`FsError::BROKEN`] and unmounts.
mod dir;
mod disk;
mod file;

use alloc::{boxed::Box, string::String, vec::Vec};
use core::fmt;
use dir::{Data, Match, Mdir, Tortoise};
use disk::*;
use file::{FILE_MAX, Lookahead, Mode, Open, TIME};
use pm_hal::nvs_flash::Flash;

const LOOKAHEAD_SIZE: usize = 128;
/// Erases of a directory block before the directory moves.
const BLOCK_CYCLES: u32 = 512;
const NAME_MAX: u32 = 255;
const ATTR_MAX: u32 = 1022;
const DISK_VERSION: u32 = 0x0002_0001;

/// A negative error code of littlefs. The numbers are those of `errno`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FsError(pub i32);
impl FsError {
    pub const NOT_FOUND: Self = FsError(-2);
    pub const IO: Self = FsError(-5);
    /// Not an open file, or opened for the other direction.
    pub const BAD_FILE: Self = FsError(-9);
    /// The file is open.
    pub const BUSY: Self = FsError(-16);
    pub const EXISTS: Self = FsError(-17);
    /// The file system is not mounted.
    pub const NOT_MOUNTED: Self = FsError(-19);
    pub const NOT_DIR: Self = FsError(-20);
    pub const IS_DIR: Self = FsError(-21);
    pub const INVALID: Self = FsError(-22);
    pub const TOO_BIG: Self = FsError(-27);
    pub const NO_SPACE: Self = FsError(-28);
    pub const NAME_TOO_LONG: Self = FsError(-36);
    pub const NOT_EMPTY: Self = FsError(-39);
    pub const CORRUPT: Self = FsError(-84);
    /// The content makes no sense. An assertion in the original.
    pub const BROKEN: Self = FsError(-2000);
}
impl fmt::Display for FsError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "littlefs error {}", self.0)
    }
}
pub type FsResult<T = ()> = Result<T, FsError>;

macro_rules! ensure {
    ($condition:expr) => {
        if !$condition {
            return Err($crate::littlefs::FsError::BROKEN);
        }
    };
}
use ensure;

/// `lfs_path_namelen`: length of the first name in a path.
fn name_len(path: &[u8]) -> usize {
    path.iter().position(|c| *c == b'/').unwrap_or(path.len())
}
/// `lfs_path_islast`
fn is_last(path: &[u8]) -> bool {
    path[name_len(path)..].iter().all(|c| *c == b'/')
}

/// The part of `lfs_t` that does not know about open files.
struct Core<F> {
    disk: Disk<F>,
    rcache: Cache,
    pcache: Cache,
    root: Pair,
    /// A sum over all commits, as a start for the choice of free blocks.
    seed: u32,
    /// The global state as it should be, as it is on disk, and what the next commit has to take over.
    gstate: Global,
    gdisk: Global,
    gdelta: Global,
}
/// `lfs_t`
struct Lfs<F> {
    core: Core<F>,
    lookahead: Lookahead,
    /// `lfs_mlist`. The index is the handle.
    open: Vec<Option<Box<Open>>>,
    name_max: u32,
    file_max: u32,
    attr_max: u32,
    inline_max: u32,
}
impl<F: Flash> Lfs<F> {
    fn new(flash: F) -> Box<Self> {
        Box::new(Lfs {
            core: Core {
                disk: Disk { flash, block_count: 0 },
                rcache: Cache::new(),
                pcache: Cache::new(),
                root: NULL_PAIR,
                seed: 0,
                gstate: Global::default(),
                gdisk: Global::default(),
                gdelta: Global::default(),
            },
            lookahead: Lookahead { start: 0, size: 0, next: 0, checkpoint: 0, used: [0; LOOKAHEAD_SIZE] },
            open: Vec::new(),
            name_max: 0,
            file_max: 0,
            attr_max: 0,
            inline_max: 0,
        })
    }
    /// `lfs_init`: the state before a mount.
    fn reset(&mut self, block_count: u32) {
        let core = &mut self.core;
        core.disk.block_count = block_count;
        core.rcache.zero();
        core.pcache.zero();
        core.root = NULL_PAIR;
        core.seed = 0;
        (core.gstate, core.gdisk, core.gdelta) = Default::default();
        self.open.clear();
        (self.name_max, self.file_max, self.attr_max) = (NAME_MAX, FILE_MAX, ATTR_MAX);
        self.inline_max = CACHE_SIZE.min(BLOCK_SIZE / 8);
    }
    fn superblock(&self) -> [u8; 24] {
        let count = self.core.disk.block_count;
        let values = [DISK_VERSION, BLOCK_SIZE, count, self.name_max, self.file_max, self.attr_max];
        let mut out = [0; 24];
        for (bytes, value) in out.chunks_mut(4).zip(values) {
            bytes.copy_from_slice(&value.to_le_bytes());
        }
        out
    }
    /// `lfs_format`
    fn format(&mut self) -> FsResult {
        let blocks = self.core.disk.flash.size() / BLOCK_SIZE;
        self.reset(blocks);
        let size = (8 * LOOKAHEAD_SIZE as u32).min(blocks);
        self.lookahead = Lookahead { start: 0, size, next: 0, checkpoint: blocks, used: [0; LOOKAHEAD_SIZE] };
        let mut root = self.alloc_dir()?;
        let superblock = self.superblock();
        let attrs = [
            (mk(kind::CREATE, 0, 0), Data::None),
            (mk(kind::SUPERBLOCK, 0, 8), Data::Bytes(b"littlefs")),
            (mk(kind::INLINE_STRUCT, 0, 24), Data::Bytes(&superblock)),
        ];
        self.commit(&mut root, None, &attrs)?;
        // Write the other block too, so that no older superblock is left.
        root.erased = false;
        self.commit(&mut root, None, &[])?;
        self.core.fetch([0, 1]).map(|_| ())
    }
    /// `lfs_mount`
    fn mount(&mut self) -> FsResult {
        self.reset(0);
        let mut dir = Mdir::START;
        let mut tortoise = Tortoise::new();
        while !is_null(dir.tail) {
            tortoise.check(&dir)?;
            // The directory with the last superblock is the root.
            let (tail, mask, wanted) = (dir.tail, mk(0x7ff, NO_ID, 0), mk(kind::SUPERBLOCK, 0, 8));
            let tag = self.core.fetch_match(&mut dir, tail, mask, wanted, &mut 0, Match::Name(b"littlefs"))?;
            if tag != 0 && !is_delete(tag) {
                self.core.root = dir.pair;
                let mut data = [0; 24];
                self.core.get(&dir, mk(0x7ff, NO_ID, 0), mk(kind::INLINE_STRUCT, 0, 24), &mut data)?;
                self.use_superblock(&data)?;
            }
            self.core.gstate = self.core.gstate.xor(self.core.global_share(&dir)?);
        }
        // With orphans the tag is not valid, which counts as one more.
        let tag = &mut self.core.gstate.tag;
        *tag = tag.wrapping_add(!is_valid(*tag) as u32);
        self.core.gdisk = self.core.gstate;
        // Start somewhere else after every change, to spread the wear.
        ensure!(self.core.disk.block_count != 0);
        self.lookahead.start = self.core.seed % self.core.disk.block_count;
        self.drop_lookahead();
        Ok(())
    }
    fn use_superblock(&mut self, data: &[u8; 24]) -> FsResult {
        let word = |i: usize| u32::from_le_bytes([data[4 * i], data[4 * i + 1], data[4 * i + 2], data[4 * i + 3]]);
        let version = word(0);
        if version >> 16 != DISK_VERSION >> 16 || version & 0xffff > DISK_VERSION & 0xffff {
            return Err(FsError::INVALID);
        }
        self.mark_superblock(version != DISK_VERSION);
        for (limit, stored) in
            [(&mut self.name_max, word(3)), (&mut self.file_max, word(4)), (&mut self.attr_max, word(5))]
        {
            if stored > *limit {
                return Err(FsError::INVALID);
            }
            if stored != 0 {
                *limit = stored;
            }
        }
        self.inline_max = self.inline_max.min(self.attr_max);
        self.core.disk.block_count = word(2);
        if word(1) != BLOCK_SIZE { Err(FsError::INVALID) } else { Ok(()) }
    }
    /// `lfs_fs_prepsuperblock`: notes that the first write has to raise the version on disk.
    fn mark_superblock(&mut self, is_old: bool) {
        let tag = &mut self.core.gstate.tag;
        *tag = (*tag & !0x200) | (is_old as u32) << 9;
    }
    /// `lfs_fs_desuperblock`
    fn update_superblock(&mut self) -> FsResult {
        if !self.core.gstate.needs_superblock() {
            return Ok(());
        }
        let mut root = self.core.fetch(self.core.root)?;
        let data = self.superblock();
        self.commit(&mut root, None, &[(mk(kind::INLINE_STRUCT, 0, 24), Data::Bytes(&data))])?;
        self.mark_superblock(false);
        Ok(())
    }

    /// `lfs_dir_getinfo`
    fn entry(&mut self, dir: &Mdir, id: u16) -> FsResult<DirEntry> {
        if id == NO_ID {
            return Ok(DirEntry { name: "/".into(), is_dir: true, size: 0 });
        }
        let mut name = [0; NAME_MAX as usize + 1];
        let name = &mut name[..self.name_max as usize + 1];
        let tag = self.core.get(dir, mk(0x780, NO_ID, 0), mk(kind::NAME, id, name.len() as u32), name)?;
        let mut data = [0; 8];
        let content = self.core.get(dir, mk(0x700, NO_ID, 0), mk(kind::STRUCT, id, 8), &mut data)?;
        let size = match type3(content) {
            kind::CTZ_STRUCT => words(data)[1],
            kind::INLINE_STRUCT => tag_size(content),
            _ => 0,
        };
        let end = name.iter().position(|c| *c == 0).unwrap_or(name.len());
        let is_dir = type3(tag) == kind::DIR;
        Ok(DirEntry { name: String::from_utf8_lossy(&name[..end]).into_owned(), is_dir, size })
    }
    /// `lfs_stat`
    fn stat(&mut self, path: &[u8]) -> FsResult<DirEntry> {
        let (mut dir, mut name) = (Mdir::START, path);
        let tag = self.core.find(&mut dir, &mut name, &mut 0)?;
        if name.contains(&b'/') && type3(tag) != kind::DIR {
            return Err(FsError::NOT_DIR);
        }
        self.entry(&dir, tag_id(tag))
    }
    /// `lfs_getattr`
    fn modified(&mut self, path: &[u8]) -> FsResult<Option<i64>> {
        let (mut dir, mut name) = (Mdir::START, path);
        let tag = self.core.find(&mut dir, &mut name, &mut 0)?;
        let mut id = tag_id(tag);
        if id == NO_ID {
            id = 0;
            dir = self.core.fetch(self.core.root)?;
        }
        let mut data = [0; 8];
        match self.core.get(&dir, mk(0x7ff, NO_ID, 0), mk(kind::USER_ATTR + TIME as u32, id, 8), &mut data) {
            Ok(_) => Ok(Some(i64::from_le_bytes(data))),
            Err(FsError::NOT_FOUND) => Ok(None),
            Err(e) => Err(e),
        }
    }
    /// `lfs_dir_open` and all of `lfs_dir_read` but `.` and `..`
    fn read_dir(&mut self, path: &[u8]) -> FsResult<Vec<DirEntry>> {
        let (mut dir, mut name) = (Mdir::START, path);
        let tag = self.core.find(&mut dir, &mut name, &mut 0)?;
        if type3(tag) != kind::DIR {
            return Err(FsError::NOT_DIR);
        }
        let id = tag_id(tag);
        let pair = if id == NO_ID { self.core.root } else { self.core.get_pair(&dir, id)? };
        dir = self.core.fetch(pair)?;
        let mut entries = Vec::new();
        loop {
            for id in 0..dir.count {
                match self.entry(&dir, id) {
                    Ok(entry) => entries.push(entry),
                    // The superblock has an id too.
                    Err(FsError::NOT_FOUND) => {}
                    Err(e) => return Err(e),
                }
            }
            if !dir.split {
                return Ok(entries);
            }
            dir = self.core.fetch(dir.tail)?;
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OpenMode {
    /// `"rb"`
    Read,
    /// `"wb"`: creates or empties the file.
    Write,
    /// `"ab"`: creates the file or writes at its end.
    Append,
}
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DirEntry {
    pub name: String,
    pub is_dir: bool,
    /// 0 for a directory.
    pub size: u32,
}
/// An open file. Only valid until the file system is unmounted or formatted.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct File(usize);

/// The file system with the rules that `esp_littlefs` adds: a time for every file, and no change of open files.
pub struct LittleFs<F> {
    lfs: Box<Lfs<F>>,
    mounted: bool,
    now: fn() -> i64,
}
impl<F: Flash> LittleFs<F> {
    /// `now` is the time in seconds that written files get. Nothing is read until [`mount`](Self::mount).
    pub fn new(flash: F, now: fn() -> i64) -> Self {
        LittleFs { lfs: Lfs::new(flash), mounted: false, now }
    }
    /// The flash below the file system. Do not write to it while mounted.
    pub fn flash(&mut self) -> &mut F {
        &mut self.lfs.core.disk.flash
    }
    pub fn is_mounted(&self) -> bool {
        self.mounted
    }
    /// Runs `f` if mounted. Unmounts if the content turns out to make no sense.
    fn with<T>(&mut self, f: impl FnOnce(&mut Lfs<F>) -> FsResult<T>) -> FsResult<T> {
        if !self.mounted {
            return Err(FsError::NOT_MOUNTED);
        }
        let result = f(&mut self.lfs);
        if matches!(result, Err(FsError::BROKEN)) {
            self.unmount();
        }
        result
    }

    pub fn mount(&mut self) -> FsResult {
        if !self.mounted {
            self.lfs.mount()?;
            self.mounted = true;
        }
        Ok(())
    }
    /// Open files are dropped without writing their last data, as `esp_littlefs` does.
    pub fn unmount(&mut self) {
        self.lfs.open.clear();
        self.mounted = false;
    }
    /// Erases all files. A mounted file system is mounted again.
    pub fn format(&mut self) -> FsResult {
        let was_mounted = self.mounted;
        self.unmount();
        self.lfs.format()?;
        if was_mounted { self.mount() } else { Ok(()) }
    }
    /// `esp_littlefs_info`: size of the file system and used bytes. If the count fails, all counts as used.
    pub fn info(&mut self) -> FsResult<(u32, u32)> {
        self.with(|fs| {
            let count = fs.core.disk.block_count;
            let used = match fs.size() {
                Err(FsError::BROKEN) => return Err(FsError::BROKEN),
                used => used.unwrap_or(count).min(count),
            };
            Ok((count * BLOCK_SIZE, used * BLOCK_SIZE))
        })
    }

    pub fn mkdir(&mut self, path: &str) -> FsResult {
        self.with(|fs| fs.make_dir(path.as_bytes()))
    }
    /// Removes a file, not a directory.
    pub fn remove(&mut self, path: &str) -> FsResult {
        self.with(|fs| {
            let entry = fs.stat(path.as_bytes())?;
            if fs.open.iter().flatten().any(|o| o.path == path) {
                return Err(FsError::BUSY);
            }
            if entry.is_dir { Err(FsError::IS_DIR) } else { fs.remove_entry(path.as_bytes()) }
        })
    }
    /// Removes an empty directory.
    pub fn remove_dir(&mut self, path: &str) -> FsResult {
        self.with(|fs| {
            let entry = fs.stat(path.as_bytes())?;
            if entry.is_dir { fs.remove_entry(path.as_bytes()) } else { Err(FsError::NOT_DIR) }
        })
    }
    /// Replaces an existing file in one step: after a power loss either the old or the new one is there.
    pub fn rename(&mut self, from: &str, to: &str) -> FsResult {
        self.with(|fs| {
            if fs.open.iter().flatten().any(|o| o.path == from || o.path == to) {
                return Err(FsError::BUSY);
            }
            fs.rename_entry(from.as_bytes(), to.as_bytes())
        })
    }
    pub fn stat(&mut self, path: &str) -> FsResult<DirEntry> {
        self.with(|fs| fs.stat(path.as_bytes()))
    }
    /// Time of the last change in seconds. `None` for files that did not come from the firmware.
    pub fn modified(&mut self, path: &str) -> FsResult<Option<i64>> {
        self.with(|fs| fs.modified(path.as_bytes()))
    }
    /// All entries but `.` and `..`, sorted by name.
    pub fn read_dir(&mut self, path: &str) -> FsResult<Vec<DirEntry>> {
        self.with(|fs| fs.read_dir(path.as_bytes()))
    }

    pub fn open(&mut self, path: &str, mode: OpenMode) -> FsResult<File> {
        let now = self.now;
        let mode = match mode {
            OpenMode::Read => Mode::Read,
            OpenMode::Write => Mode::Write,
            OpenMode::Append => Mode::Append,
        };
        self.with(|fs| {
            let i = fs.open_file(path.as_bytes(), mode)?;
            if let Some(open) = &mut fs.open[i] {
                open.path = path.into();
            }
            // `esp_littlefs` does this, so that an emptied file is empty at once. It ignores errors.
            if mode != Mode::Read && fs.sync_now(i, now) == Err(FsError::BROKEN) {
                return Err(FsError::BROKEN);
            }
            Ok(File(i))
        })
    }
    /// Returns less than asked for only at the end of the file.
    pub fn read(&mut self, file: File, data: &mut [u8]) -> FsResult<usize> {
        self.with(|fs| fs.read_file(file.0, data))
    }
    /// Writes all of `data`. It is safe from power loss after [`sync`](Self::sync) or [`close`](Self::close).
    pub fn write(&mut self, file: File, data: &[u8]) -> FsResult {
        self.with(|fs| fs.write_file(file.0, data))
    }
    pub fn sync(&mut self, file: File) -> FsResult {
        let now = self.now;
        self.with(|fs| fs.sync_now(file.0, now))
    }
    /// The file is closed even if this fails to write its last data. Then the old content stays.
    pub fn close(&mut self, file: File) -> FsResult {
        let now = self.now;
        self.with(|fs| {
            fs.set_time(file.0, now)?;
            fs.close_file(file.0)
        })
    }
}
impl<F: Flash> Lfs<F> {
    fn set_time(&mut self, i: usize, now: fn() -> i64) -> FsResult {
        let open = self.open.get_mut(i).and_then(|o| o.as_deref_mut()).ok_or(FsError::BAD_FILE)?;
        if open.write {
            open.time = now();
        }
        Ok(())
    }
    fn sync_now(&mut self, i: usize, now: fn() -> i64) -> FsResult {
        self.set_time(i, now)?;
        self.sync_file(i)
    }
}
