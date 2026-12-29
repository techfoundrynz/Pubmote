//! Runs the scripts of `firmware/tests/tools/lfs_ref/generate.py` and compares every answer with the original
//! littlefs C library: result, number of flash operations and checksum of the whole partition. So both leave
//! the same bytes in flash after every command, also after power losses and corruption.
use pm_hal::{EspResult, RamFlash, nvs_flash::Flash};
use pm_storage::littlefs::{DirEntry, File, FsError, FsResult, LittleFs, OpenMode};
use std::{
    cell::Cell,
    cell::RefCell,
    panic::AssertUnwindSafe,
    rc::Rc,
    sync::{LazyLock, Mutex},
};

const BLOCK: usize = 4096;

fn crc32(start: u32, data: &[u8]) -> u32 {
    static TABLE: LazyLock<[u32; 256]> = LazyLock::new(|| {
        std::array::from_fn(|i| (0..8).fold(i as u32, |c, _| (c >> 1) ^ if c & 1 != 0 { 0xEDB8_8320 } else { 0 }))
    });
    !data.iter().fold(!start, |crc, b| TABLE[(crc as u8 ^ b) as usize] ^ (crc >> 8))
}
fn pattern(len: usize, mut seed: u32) -> Vec<u8> {
    let next = |_| {
        seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
        (seed >> 16) as u8
    };
    (0..len).map(next).collect()
}

thread_local!(static NOW: Cell<i64> = const { Cell::new(0) });

/// The test keeps access to the flash, also after a failed assertion inside littlefs.
#[derive(Clone)]
struct Shared(Rc<RefCell<(RamFlash, Vec<bool>)>>);
impl Shared {
    fn new(flash: RamFlash) -> Self {
        let blocks = flash.data.len() / BLOCK;
        Shared(Rc::new(RefCell::new((flash, vec![true; blocks]))))
    }
}
impl Flash for Shared {
    fn size(&self) -> u32 {
        self.0.borrow().0.data.len() as u32
    }
    fn read(&mut self, offset: u32, data: &mut [u8]) -> EspResult {
        self.0.borrow().0.read(offset, data)
    }
    fn write(&mut self, offset: u32, data: &[u8]) -> EspResult {
        let mut shared = self.0.borrow_mut();
        shared.1[offset as usize / BLOCK] = true;
        Flash::write(&mut shared.0, offset, data)
    }
    fn erase(&mut self, offset: u32, size: u32) -> EspResult {
        let mut shared = self.0.borrow_mut();
        shared.1[offset as usize / BLOCK] = true;
        shared.0.erase(offset, size)
    }
}

struct Runner {
    flash: Shared,
    fs: LittleFs<Shared>,
    /// Stays open over commands, like the upload of the game store.
    kept: Option<File>,
    block_crc: Vec<u32>,
}
impl Runner {
    fn new(flash: RamFlash) -> Self {
        let flash = Shared::new(flash);
        let blocks = flash.size() as usize / BLOCK;
        Runner { fs: Self::fs(&flash), flash, kept: None, block_crc: vec![0; blocks] }
    }
    fn fs(flash: &Shared) -> LittleFs<Shared> {
        LittleFs::new(flash.clone(), || NOW.get())
    }
    fn reboot(&mut self) -> FsResult {
        self.fs = Self::fs(&self.flash);
        self.kept = None;
        self.flash.0.borrow_mut().0.restore_power();
        self.fs.mount()
    }
    fn write_pattern(&mut self, file: File, len: usize, seed: u32, chunk: usize) -> FsResult {
        pattern(len, seed).chunks(chunk).try_for_each(|part| self.fs.write(file, part))
    }
    fn read_all(&mut self, path: &str) -> FsResult<Vec<u8>> {
        let file = self.fs.open(path, OpenMode::Read)?;
        let mut all = Vec::new();
        let mut part = [0; 700];
        let result = loop {
            match self.fs.read(file, &mut part) {
                Ok(0) => break Ok(all),
                Ok(n) => all.extend_from_slice(&part[..n]),
                Err(e) => break Err(e),
            }
        };
        let _ = self.fs.close(file);
        result
    }

    /// The result number and text of one command.
    fn run(&mut self, command: &str) -> (i32, String) {
        let word: Vec<&str> = command.split_whitespace().collect();
        let number = |i: usize| word[i].parse::<u32>().unwrap();
        let mut out = "-".to_string();
        let needs_mount = !matches!(word[0], "blank" | "load" | "cut" | "poke" | "format" | "reboot");
        if needs_mount && !self.fs.is_mounted() {
            return (-1000, out);
        }
        let needs_file = matches!(word[0], "chunk" | "sync" | "end");
        if needs_file && self.kept.is_none() || word[0] == "begin" && self.kept.is_some() {
            return (-1001, out);
        }
        let kind = |e: &DirEntry| if e.is_dir { 2 } else { 1 };
        let result: FsResult<i32> = match word[0] {
            "blank" => {
                *self = Runner::new(RamFlash::new(number(1) as usize * BLOCK));
                Ok(0)
            }
            "load" => {
                let image = std::fs::read(format!("../../tests/golden/littlefs/{}", word[1])).unwrap();
                *self = Runner::new(RamFlash::from_image(&image));
                Ok(0)
            }
            "cut" => {
                let flash = &mut self.flash.0.borrow_mut().0;
                flash.cut_after = Some(number(1));
                flash.cut_bytes = number(2) as usize;
                Ok(0)
            }
            "poke" => {
                let mut flash = self.flash.0.borrow_mut();
                flash.0.data[number(1) as usize] = u8::from_str_radix(word[2], 16).unwrap();
                flash.1[number(1) as usize / BLOCK] = true;
                Ok(0)
            }
            "format" => {
                self.kept = None;
                self.fs.format().map(|_| 0)
            }
            "reboot" => self.reboot().map(|_| 0),
            "mkdir" => self.fs.mkdir(word[1]).map(|_| 0),
            "rm" => match self.fs.remove(word[1]) {
                Err(FsError::IS_DIR) => self.fs.remove_dir(word[1]).map(|_| 0),
                result => result.map(|_| 0),
            },
            "mv" => self.fs.rename(word[1], word[2]).map(|_| 0),
            "stat" => self.fs.stat(word[1]).map(|e| {
                out = format!("{}:{}:{}", kind(&e), e.size, e.name);
                0
            }),
            "time" => match self.fs.modified(word[1]) {
                Ok(Some(time)) => {
                    out = time.to_string();
                    Ok(8)
                }
                Ok(None) => Ok(-61),
                Err(e) => Err(e),
            },
            "used" => self.fs.info().map(|(total, used)| {
                out = (total as usize / BLOCK).to_string();
                (used as usize / BLOCK) as i32
            }),
            "ls" => self.fs.read_dir(word[1]).map(|entries| {
                let text: String = entries.iter().map(|e| format!("{}:{}:{};", e.name, kind(e), e.size)).collect();
                out = format!("{}:{:08x}", entries.len(), crc32(0, text.as_bytes()));
                0
            }),
            "read" => self.read_all(word[1]).map(|data| {
                out = format!("{}:{:08x}", data.len(), crc32(0, &data));
                0
            }),
            "write" | "append" => {
                let (len, seed, chunk) = (number(2) as usize, number(3), number(4) as usize);
                NOW.set(seed as i64);
                let mode = if word[0] == "write" { OpenMode::Write } else { OpenMode::Append };
                self.fs.open(word[1], mode).and_then(|file| {
                    let written = self.write_pattern(file, len, seed, chunk);
                    NOW.set(seed as i64 + 1);
                    let closed = self.fs.close(file);
                    written.and(closed).map(|_| 0)
                })
            }
            "begin" => {
                NOW.set(number(2) as i64);
                self.fs.open(word[1], OpenMode::Write).map(|file| {
                    self.kept = Some(file);
                    0
                })
            }
            "chunk" => self.write_pattern(self.kept.unwrap(), number(1) as usize, number(2), 4096).map(|_| 0),
            "sync" => {
                NOW.set(number(1) as i64);
                self.fs.sync(self.kept.unwrap()).map(|_| 0)
            }
            "end" => {
                NOW.set(number(1) as i64);
                let file = self.kept.take().unwrap();
                self.fs.close(file).map(|_| 0)
            }
            other => panic!("unknown command {other}"),
        };
        match result {
            Ok(n) => (n, out),
            Err(FsError(e)) => (e, "-".into()),
        }
    }
    fn answer(&mut self, command: &str) -> String {
        let (result, out) = std::panic::catch_unwind(AssertUnwindSafe(|| self.run(command))).unwrap_or_else(|_| {
            // The firmware restarts here.
            self.fs = Self::fs(&self.flash);
            self.kept = None;
            (-2000, "-".into())
        });
        let mut shared = self.flash.0.borrow_mut();
        let (flash, changed) = &mut *shared;
        let mut crc = 0;
        for (b, changed) in changed.iter_mut().enumerate() {
            if std::mem::take(changed) {
                self.block_crc[b] = crc32(0, &flash.data[b * BLOCK..][..BLOCK]);
            }
            crc = crc32(crc, &self.block_crc[b].to_le_bytes());
        }
        format!("{result} {out} {} {crc:08x}", flash.ops)
    }
}

#[test]
fn same_answers_and_flash_content_as_the_c_library() {
    let _g = pm_hal::fake::start();
    let path = std::env::var("LFS_SCRIPTS").unwrap_or("../../tests/golden/littlefs/scripts.txt".into());
    let scripts = std::fs::read_to_string(&path).unwrap();
    // Corrupt file systems fail assertions of littlefs on purpose. Do not print those.
    let hook = std::panic::take_hook();
    static LAST_PANIC: Mutex<String> = Mutex::new(String::new());
    std::panic::set_hook(Box::new(|info| {
        eprintln!("{info}");
        *LAST_PANIC.lock().unwrap() = info.to_string();
    }));
    let mut runner = Runner::new(RamFlash::new(BLOCK));
    let mut history = Vec::new();
    let mut difference = None;
    for line in scripts.lines() {
        let (command, expected) = line.split_once(" => ").unwrap();
        if command.starts_with("blank") || command.starts_with("load") {
            history.clear();
        }
        history.push(command);
        let answer = runner.answer(command);
        // `info` counts at most the size and does not fail, as `esp_littlefs_info`. Blocks can count twice.
        let word: Vec<&str> = expected.split(' ').collect();
        let same = match word[0].parse().unwrap() {
            0.. if command == "used" => {
                let (used, total): (u32, u32) = (word[0].parse().unwrap(), word[1].parse().unwrap());
                answer == format!("{} {}", used.min(total), word[1..].join(" "))
            }
            // mklittlefs stores the time in 4 bytes and the firmware in 8. `modified` does not tell the length.
            4 if command.starts_with("time ") => answer.split(' ').skip(1).eq(word[1..].iter().copied()),
            -999..0 if command == "used" => answer.split(' ').skip(2).eq(word[2..].iter().copied()),
            // The original also shows what it read before the error.
            -999..0 => answer == format!("{} - {}", word[0], word[2..].join(" ")),
            _ => answer == expected,
        };
        if !same {
            if let Ok(path) = std::env::var("LFS_DUMP") {
                std::fs::write(path, &runner.flash.0.borrow().0.data).unwrap();
            }
            let panic = LAST_PANIC.lock().unwrap();
            difference =
                Some(format!("{answer}\ninstead of\n{expected}\nafter\n{}\nlast panic: {panic}", history.join("\n")));
            break;
        }
    }
    std::panic::set_hook(hook);
    assert!(difference.is_none(), "{}", difference.unwrap());
}
