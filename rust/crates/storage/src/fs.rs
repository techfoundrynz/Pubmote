//! The `littlefs` partition. Paths start at its root: `/games/x.lua` is `/littlefs/games/x.lua` in the C++
//! firmware. Every function uses the flash in the calling task: see the rules in `flash.rs`. It needs about
//! 3 KB of stack.
pub use crate::littlefs::{DirEntry, FsError, FsResult, OpenMode};
use crate::littlefs::{File as Slot, LittleFs};
use pm_hal::{
    EspErr, EspResult,
    flash::{self, Partition},
    sync::{Mutex, MutexGuard},
    time,
};

const PARTITION: &str = "littlefs";
struct State {
    /// `None` until the partition was found.
    fs: Option<LittleFs<Partition>>,
    /// Counts formats, so a [`File`] from before is not mistaken for a new one.
    generation: u32,
    /// Host tests: which flash chip this belongs to.
    chip: u32,
}
static STATE: Mutex<State> = Mutex::new(State { fs: None, generation: 0, chip: 0 });

fn lock() -> MutexGuard<'static, State> {
    let mut state = STATE.lock();
    let chip = flash::chip_generation();
    if state.chip != chip {
        *state = State { fs: None, generation: state.generation + 1, chip };
    }
    state
}

fn with<R>(f: impl FnOnce(&mut LittleFs<Partition>) -> FsResult<R>) -> FsResult<R> {
    f(lock().fs.as_mut().ok_or(FsError::NOT_MOUNTED)?)
}
fn create(state: &mut State) -> EspResult<&mut LittleFs<Partition>> {
    if state.fs.is_none() {
        let partition = flash::find(flash::TYPE_DATA, None, Some(PARTITION)).ok_or(EspErr::NOT_FOUND)?;
        // The C++ firmware never sets the clock, so time() counts from the start there too.
        state.fs = Some(LittleFs::new(partition, || time::now_ms() / 1000));
    }
    state.fs.as_mut().ok_or(EspErr::NOT_FOUND)
}
/// `esp_vfs_littlefs_register` without formatting: fails if there is no valid file system. Does nothing if
/// already mounted.
pub fn mount() -> EspResult {
    create(&mut lock())?.mount().map_err(|_| EspErr::FAIL)
}
pub fn is_mounted() -> bool {
    lock().fs.as_ref().is_some_and(LittleFs::is_mounted)
}
/// `esp_littlefs_format`: erases all files. A mounted file system stays mounted, but open files are gone.
pub fn format() -> EspResult {
    let mut state = lock();
    state.generation += 1;
    create(&mut state)?.format().map_err(|_| EspErr::FAIL)
}
/// `esp_littlefs_info`: size and used bytes.
pub fn info() -> FsResult<(u32, u32)> {
    with(|fs| fs.info())
}
pub fn mkdir(path: &str) -> FsResult {
    with(|fs| fs.mkdir(path))
}
/// Removes a file, not a directory.
pub fn remove(path: &str) -> FsResult {
    with(|fs| fs.remove(path))
}
/// Replaces an existing file in one step: after a power loss either the old or the new one is there.
pub fn rename(from: &str, to: &str) -> FsResult {
    with(|fs| fs.rename(from, to))
}
pub fn stat(path: &str) -> FsResult<DirEntry> {
    with(|fs| fs.stat(path))
}
/// All entries but `.` and `..`, sorted by name.
pub fn read_dir(path: &str) -> FsResult<alloc::vec::Vec<DirEntry>> {
    with(|fs| fs.read_dir(path))
}

/// An open file. Dropping it closes it. Use [`close`](Self::close) to learn whether the last data was written.
pub struct File {
    slot: Option<Slot>,
    generation: u32,
}
impl File {
    pub fn open(path: &str, mode: OpenMode) -> FsResult<File> {
        let mut state = lock();
        let generation = state.generation;
        let slot = state.fs.as_mut().ok_or(FsError::NOT_MOUNTED)?.open(path, mode)?;
        Ok(File { slot: Some(slot), generation })
    }
    fn with<R>(&self, f: impl FnOnce(&mut LittleFs<Partition>, Slot) -> FsResult<R>) -> FsResult<R> {
        let mut state = lock();
        if self.generation != state.generation {
            return Err(FsError::BAD_FILE);
        }
        let fs = state.fs.as_mut().ok_or(FsError::NOT_MOUNTED)?;
        f(fs, self.slot.ok_or(FsError::BAD_FILE)?)
    }
    /// Returns less than asked for only at the end of the file.
    pub fn read(&mut self, data: &mut [u8]) -> FsResult<usize> {
        self.with(|fs, slot| fs.read(slot, data))
    }
    /// Writes all of `data`. It is safe from power loss after [`sync`](Self::sync) or [`close`](Self::close).
    pub fn write(&mut self, data: &[u8]) -> FsResult {
        self.with(|fs, slot| fs.write(slot, data))
    }
    pub fn sync(&mut self) -> FsResult {
        self.with(|fs, slot| fs.sync(slot))
    }
    /// The file is closed even if this fails.
    pub fn close(mut self) -> FsResult {
        let result = self.with(|fs, slot| fs.close(slot));
        self.slot = None;
        result
    }
}
impl Drop for File {
    fn drop(&mut self) {
        if self.slot.is_some() {
            let _ = self.with(|fs, slot| fs.close(slot));
        }
    }
}
