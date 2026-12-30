//! Firmware releases: the release list of the server, asset addresses and version numbers.
use crate::json::Json;
use alloc::{format, string::String, vec::Vec};
use core::sync::atomic::{AtomicU8, Ordering::SeqCst};

/// The release list must be shorter than this.
pub const MANIFEST_CAPACITY: usize = 2048;
/// The list has two levels. The JSON reader is recursive, and a server must not be able to use up the stack.
const MANIFEST_NESTING: usize = 16;

/// A firmware image that can be installed.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Asset {
    pub url: String,
    pub tag: String,
}
/// Newest release per channel, `None` if the channel has none.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct AssetUrls {
    pub stable: Option<Asset>,
    pub prerelease: Option<Asset>,
    pub nightly: Option<Asset>,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ManifestError {
    /// Not what the server should send.
    Invalid,
    /// No channel has a release for this board.
    NoRelease,
}

/// Only release files of our own repository may start an update. GitHub then redirects to its file server.
pub fn valid_asset_url(url: &str) -> bool {
    let Some(repository) = url.strip_prefix("https://github.com/techfoundrynz/") else { return false };
    let ours = ["Pubmote/releases/download/", "pubmote/releases/download/"].iter().any(|p| repository.starts_with(p));
    ours && url.len() < 512
        && url.ends_with(".bin")
        && url.bytes().all(|c| c.is_ascii_graphic() && !matches!(c, b'?' | b'#' | b'\\'))
}

/// Address of the release list. `None` for an impossible board name.
pub fn manifest_url(server: &str, board: &str) -> Option<String> {
    let valid = (1..=96).contains(&board.len())
        && board.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_');
    valid.then(|| format!("{server}/ota/v1/releases?board={board}"))
}
pub fn parse_manifest(text: &str) -> Result<AssetUrls, ManifestError> {
    if nesting(text) > MANIFEST_NESTING {
        return Err(ManifestError::Invalid);
    }
    let root = Json::parse(text).ok_or(ManifestError::Invalid)?;
    let channel = |name| read_channel(root.get(name)).ok_or(ManifestError::Invalid);
    let assets =
        AssetUrls { stable: channel("stable")?, prerelease: channel("prerelease")?, nightly: channel("nightly")? };
    if assets == AssetUrls::default() { Err(ManifestError::NoRelease) } else { Ok(assets) }
}
/// `None` if the entry is missing or wrong, `Some(None)` for a channel without a release.
fn read_channel(channel: Option<&Json>) -> Option<Option<Asset>> {
    let channel = match channel? {
        Json::Null => return Some(None),
        channel => channel,
    };
    let url = channel.get("url")?.as_str()?;
    let tag = channel.get("tag")?.as_str()?;
    (valid_asset_url(url) && (1..32).contains(&tag.len())).then(|| Some(Asset { url: url.into(), tag: tag.into() }))
}
/// Depth of the brackets in a JSON text.
pub(crate) fn nesting(text: &str) -> usize {
    let (mut depth, mut deepest) = (0usize, 0);
    let (mut in_string, mut escaped) = (false, false);
    for c in text.bytes() {
        match c {
            _ if escaped => escaped = false,
            b'\\' if in_string => escaped = true,
            b'"' => in_string = !in_string,
            b'[' | b'{' if !in_string => depth += 1,
            b']' | b'}' if !in_string => depth = depth.saturating_sub(1),
            _ => {}
        }
        deepest = deepest.max(depth);
    }
    deepest
}

/// Compares by major, then minor, then patch.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct FirmwareVersion {
    pub major: i32,
    pub minor: i32,
    pub patch: i32,
}
impl FirmwareVersion {
    /// Reads `major.minor.patch` after an optional `v`. Numbers that are missing stay 0, and what follows the third
    /// one is ignored.
    pub fn parse(text: &str) -> Self {
        let mut version = FirmwareVersion::default();
        let mut rest = without_v(text);
        for (index, part) in [&mut version.major, &mut version.minor, &mut version.patch].into_iter().enumerate() {
            if index > 0 {
                let Some(next) = rest.strip_prefix('.') else { break };
                rest = next;
            }
            let Some((number, next)) = scan_number(rest) else { break };
            *part = number;
            rest = next;
        }
        version
    }
}
/// The version without its `v`.
pub fn without_v(text: &str) -> &str {
    text.strip_prefix(['v', 'V']).unwrap_or(text)
}
/// A decimal number after optional spaces and a sign, limited to the range of an `i32`, and the text behind it.
fn scan_number(text: &str) -> Option<(i32, &str)> {
    let text = text.trim_start_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']);
    let (sign, digits) = match text.as_bytes().first()? {
        b'-' => (-1, &text[1..]),
        b'+' => (1, &text[1..]),
        _ => (1, text),
    };
    let end = digits.find(|c: char| !c.is_ascii_digit()).unwrap_or(digits.len());
    if end == 0 {
        return None;
    }
    let number = digits[..end].bytes().fold(0i64, |n, c| n.saturating_mul(10).saturating_add((c - b'0').into()));
    let number = (sign * number).clamp(i32::MIN.into(), i32::MAX.into()) as i32;
    Some((number, &digits[end..]))
}

/// The download progress on the screen.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Progress {
    last_percent: Option<u64>,
}
impl Progress {
    /// The text for the screen when the percentage has changed. `total` is 0 if the server did not tell.
    pub fn text(&mut self, done: u64, total: u64) -> Option<String> {
        let percent = (done * 100).checked_div(total).unwrap_or(0);
        if self.last_percent.replace(percent) == Some(percent) {
            return None;
        }
        Some(format!("Downloading...\n{percent}%\n{}/{} KB", done / 1024, total / 1024))
    }
}

/// An update that the user can choose.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Offer {
    /// As shown in the list.
    pub name: String,
    pub url: String,
}
/// Stable and prerelease, each only if it is newer than the installed version. Nightly builds are not offered.
/// `parse` is [`FirmwareVersion::parse`], or a version of it that also writes the log.
pub fn newer_releases(
    assets: &AssetUrls,
    installed: FirmwareVersion,
    parse: impl Fn(&str) -> FirmwareVersion,
) -> Vec<Offer> {
    // Always calls `parse` for both tags, also for a missing one, because it may write the log.
    let newer = |asset: &Option<Asset>| parse(asset.as_ref().map_or("", |a| &a.tag)) > installed;
    let (stable, prerelease) = (newer(&assets.stable), newer(&assets.prerelease));
    let offer = |asset: &Asset, note: &str| Offer { name: format!("{}{note}", asset.tag), url: asset.url.clone() };
    let stable = assets.stable.as_ref().filter(|_| stable).map(|a| offer(a, ""));
    let prerelease = assets.prerelease.as_ref().filter(|_| prerelease).map(|a| offer(a, " (Prerelease)"));
    stable.into_iter().chain(prerelease).collect()
}

const IDLE: u8 = 0;
const DOWNLOADING: u8 = 1;
const CANCELLED: u8 = 2;
const COMMITTING: u8 = 3;
/// Decides between leaving the page and the last step of an update. Once the last step has begun, the user can no
/// longer leave.
pub struct OtaGate(AtomicU8);
impl OtaGate {
    #[allow(clippy::new_without_default)]
    pub const fn new() -> Self {
        OtaGate(AtomicU8::new(IDLE))
    }
    pub fn start(&self) {
        self.0.store(DOWNLOADING, SeqCst);
    }
    pub fn finish(&self) {
        self.0.store(IDLE, SeqCst);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(SeqCst) == CANCELLED
    }
    /// True if the last step may begin. False after a cancel.
    pub fn begin_commit(&self) -> bool {
        self.0.compare_exchange(DOWNLOADING, COMMITTING, SeqCst, SeqCst).is_ok()
    }
    /// False if it is too late.
    pub fn request_cancel(&self) -> bool {
        self.0.compare_exchange(DOWNLOADING, CANCELLED, SeqCst, SeqCst) != Err(COMMITTING)
    }
}
