//! The installed Lua games in `/games` of the `littlefs` partition, and their upload over the console.
//! These functions use the flash in the calling task, so call them on `Worker`.
use crate::fs::{self, File, FsResult, OpenMode};
use alloc::{format, string::String, vec::Vec};
use pm_core::json::Json;
use pm_hal::sync::Mutex;
use sha2::{Digest, Sha256};

pub const GAME_MAX_BYTES: usize = 131_072;
pub const GAME_MAX_INSTALLED: usize = 12;
const ROOT: &str = "/games";
const STAGED: &str = "/games/.upload";
const PREFIX: &[u8] = b"-- pubmote-game ";
/// The line with the metadata must end within so many bytes.
const HEADER_MAX: usize = 256;
/// Longest texts in bytes.
const ID_MAX: usize = 23;
const TITLE_MAX: usize = 47;
const VERSION_MAX: usize = 23;
const CHUNK_MAX: usize = 256;

#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct GameInfo {
    pub id: String,
    pub title: String,
    pub version: String,
}

fn valid_id(id: &str) -> bool {
    (1..=ID_MAX).contains(&id.len()) && id.bytes().all(|c| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-'))
}
fn path(id: &str) -> String {
    format!("{ROOT}/{id}.lua")
}

/// Never formats: a partition that cannot be mounted stays as it is.
pub fn game_store_mount() -> bool {
    if fs::is_mounted() {
        return true;
    }
    if fs::mount().is_err() {
        return false;
    }
    let _ = fs::mkdir(ROOT); // It normally exists.
    true
}
/// Reads the first line of a game.
pub fn game_store_metadata(source: &[u8]) -> Option<GameInfo> {
    let line = source[..source.len().min(HEADER_MAX)].split_inclusive(|c| *c == b'\n').next()?;
    let header = String::from_utf8_lossy(line.strip_suffix(b"\n")?.strip_prefix(PREFIX)?);
    let json = Json::parse(&header)?;
    if json.get("api")?.as_number()? != 1.0 {
        return None;
    }
    let text = |key, max| {
        let text = json.get(key)?.as_str()?;
        (1..=max).contains(&text.len()).then(|| String::from(text))
    };
    let info =
        GameInfo { id: text("id", ID_MAX)?, title: text("title", TITLE_MAX)?, version: text("version", VERSION_MAX)? };
    valid_id(&info.id).then_some(info)
}
/// The first `max` bytes of a game.
fn read(id: &str, max: usize) -> Option<Vec<u8>> {
    if !valid_id(id) || !game_store_mount() {
        return None;
    }
    let path = path(id);
    let size = fs::stat(&path).ok()?.size as usize;
    if !(1..=GAME_MAX_BYTES).contains(&size) {
        return None;
    }
    let len = size.min(max);
    let mut data = Vec::new();
    data.try_reserve_exact(len).ok()?;
    data.resize(len, 0);
    let mut file = File::open(&path, OpenMode::Read).ok()?;
    (file.read(&mut data) == Ok(len)).then_some(data)
}
/// The source code of a game.
pub fn game_store_read(id: &str) -> Option<Vec<u8>> {
    read(id, GAME_MAX_BYTES)
}
/// Up to `capacity` games with valid metadata.
pub fn game_store_list(capacity: usize) -> Vec<GameInfo> {
    if !game_store_mount() {
        return Vec::new();
    }
    let entries = fs::read_dir(ROOT).unwrap_or_default();
    let games = entries.iter().filter_map(|entry| {
        let id = entry.name.strip_suffix(".lua")?;
        // The metadata is in the first line, so the start of the file is enough.
        game_store_metadata(&read(id, HEADER_MAX)?).filter(|info| info.id == id)
    });
    games.take(capacity).collect()
}

/// One upload at a time. The staged file never replaces the installed game before the commit.
struct Upload {
    file: File,
    id: String,
    expected_hash: String,
    expected_size: usize,
    written: usize,
    hash: Sha256,
}
static UPLOAD: Mutex<Option<Upload>> = Mutex::new(None);

fn abort(upload: &mut Option<Upload>) {
    *upload = None; // closes the file
    let _ = fs::remove(STAGED); // It normally does not exist.
}
/// `strtoul` with base 10, if all of the text is a number.
fn number(text: &str) -> Option<usize> {
    let text = text.trim_start_matches([' ', '\t', '\n', '\x0b', '\x0c', '\r']);
    let (negative, digits) = match text.strip_prefix('-') {
        Some(digits) => (true, digits),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    if digits.is_empty() || !digits.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let value: u32 = digits.parse().unwrap_or(u32::MAX);
    Some(if negative { value.wrapping_neg() } else { value } as usize)
}
fn from_hex(text: &str) -> Option<Vec<u8>> {
    let digit = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    };
    let (pairs, rest) = text.as_bytes().as_chunks::<2>();
    if pairs.is_empty() || !rest.is_empty() || pairs.len() > CHUNK_MAX {
        return None;
    }
    pairs.iter().map(|[a, b]| Some(digit(*a)? << 4 | digit(*b)?)).collect()
}

const INVALID: &str = "Invalid command or unformatted LittleFS";
type CommandResult = Result<(), &'static str>;
fn done<T>(result: FsResult<T>) -> CommandResult {
    result.map(|_| ()).map_err(|_| INVALID)
}
/// The console command `game`. `argv` starts with the command name. The error is the text for the console.
pub fn game_command(argv: &[&str]) -> CommandResult {
    let mut upload = UPLOAD.lock();
    if let [_, "format", "ERASE_LITTLEFS"] = argv {
        abort(&mut upload);
        fs::format().map_err(|_| INVALID)?;
        let mounted = game_store_mount();
        let _ = fs::mkdir(ROOT); // The mount does not make it if the file system was in use before.
        return if mounted { Ok(()) } else { Err(INVALID) };
    }
    if !game_store_mount() {
        return Err(INVALID);
    }
    match argv {
        [_, "begin", id, size, hash] if valid_id(id) => {
            abort(&mut upload);
            *upload = Some(begin(id, size, hash)?);
            Ok(())
        }
        [_, "chunk", offset, hex] if let Some(open) = &mut *upload => {
            let result = chunk(open, offset, hex);
            if result.is_none() {
                abort(&mut upload);
            }
            result.ok_or(INVALID)
        }
        [_, "commit"] if upload.as_ref().is_some_and(|u| u.written == u.expected_size) => {
            let result = upload.take().and_then(commit);
            abort(&mut upload);
            result.ok_or(INVALID)
        }
        [_, "remove", id] if valid_id(id) => done(fs::remove(&path(id))),
        [_, "abort"] => {
            abort(&mut upload);
            Ok(())
        }
        _ => Err(INVALID),
    }
}
fn begin(id: &str, size: &str, hash: &str) -> Result<Upload, &'static str> {
    let expected_size = number(size).filter(|size| (1..=GAME_MAX_BYTES).contains(size)).ok_or(INVALID)?;
    if hash.len() != 64 || !hash.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')) {
        return Err(INVALID);
    }
    // 8 KB stay free for metadata and for replacing the installed file.
    if !fs::info().is_ok_and(|(total, used)| (total - used) as usize > expected_size + 8192) {
        return Err("Not enough filesystem space");
    }
    let file = File::open(STAGED, OpenMode::Write).map_err(|_| INVALID)?;
    Ok(Upload { file, id: id.into(), expected_hash: hash.into(), expected_size, written: 0, hash: Sha256::new() })
}
fn chunk(upload: &mut Upload, offset: &str, hex: &str) -> Option<()> {
    let data = from_hex(hex)?;
    if number(offset)? != upload.written || upload.written + data.len() > upload.expected_size {
        return None;
    }
    upload.file.write(&data).ok()?;
    upload.hash.update(&data);
    upload.written += data.len();
    Some(())
}
fn commit(upload: Upload) -> Option<()> {
    let closed = upload.file.close();
    let hash: String = upload.hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
    if hash != upload.expected_hash || closed.is_err() {
        return None;
    }
    let mut header = [0; HEADER_MAX - 1];
    let mut file = File::open(STAGED, OpenMode::Read).ok()?;
    let len = file.read(&mut header).ok()?;
    drop(file);
    game_store_metadata(&header[..len]).filter(|info| info.id == upload.id)?;
    fs::rename(STAGED, &path(&upload.id)).ok()
}
