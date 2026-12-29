//! Directories: a log of tags in a pair of blocks. One of the two always holds the last complete commit, so a
//! power loss never destroys anything. The names in the comments are those of the functions in the C library.
use super::{BLOCK_CYCLES, Core, FsError, FsResult, Lfs, disk::*, ensure, is_last, name_len};
use core::cmp::Ordering;
use pm_hal::nvs_flash::Flash;

/// `lfs_mdir_t`: what is known about the last commit of a pair of blocks.
#[derive(Clone, Copy)]
pub struct Mdir {
    pub pair: Pair,
    pub rev: u32,
    pub off: u32,
    pub etag: Tag,
    pub count: u16,
    pub erased: bool,
    /// The files go on in `tail`. Otherwise `tail` is just the next directory in the list of all.
    pub split: bool,
    pub tail: Pair,
}
impl Mdir {
    /// To start a walk over all directories.
    pub const START: Self =
        Mdir { pair: NULL_PAIR, rev: 0, off: 0, etag: 0, count: 0, erased: false, split: false, tail: [0, 1] };
}

/// Where the data of a tag comes from.
#[derive(Clone, Copy)]
pub enum Data<'a> {
    None,
    Bytes(&'a [u8]),
    Disk {
        block: u32,
        off: u32,
    },
    /// `FROM_MOVE`: all tags of a file in this directory.
    Move(&'a Mdir),
    /// `FROM_USER_ATTRS`: type and value.
    UserAttrs(&'a [(u8, [u8; 8])]),
}
pub type Attr<'a> = (Tag, Data<'a>);

/// `struct lfs_commit`
pub struct Commit {
    block: u32,
    off: u32,
    ptag: Tag,
    crc: u32,
    begin: u32,
    end: u32,
}
impl Commit {
    fn new(block: u32, off: u32, ptag: Tag) -> Self {
        Commit { block, off, ptag, crc: !0, begin: off, end: BLOCK_SIZE - 8 }
    }
}
/// What `traverse` does with the tags.
enum Output {
    Size(u32),
    Commit(Commit),
}
/// What `fetch_match` looks for.
#[derive(Clone, Copy)]
pub enum Match<'a> {
    Nothing,
    Name(&'a [u8]),
    Child(Pair),
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Done,
    /// `LFS_OK_RELOCATED`
    Relocated,
    /// `LFS_OK_DROPPED`: the directory block is empty and has to leave the list.
    Dropped,
}

/// One level of `traverse`.
#[derive(Clone, Copy)]
struct Level<'a> {
    dir: &'a Mdir,
    off: u32,
    ptag: Tag,
    attrs: &'a [Attr<'a>],
    tmask: Tag,
    ttag: Tag,
    begin: u16,
    end: u16,
    diff: i16,
    /// Tags go to the filter of the level below, not to the output.
    filter: bool,
    tag: Tag,
    data: Data<'a>,
}

/// `lfs_dir_traverse_filter`: whether a later `tag` replaces `filtered`. Follows changes of its id.
fn filter(filtered: &mut Tag, tag: Tag) -> bool {
    // Tags with the 0x100 bit are unique, others replace all of their group.
    let mask = if tag & mk(0x100, 0, 0) != 0 { mk(0x7ff, NO_ID, 0) } else { mk(0x700, NO_ID, 0) };
    if mask & tag == mask & *filtered
        || is_delete(*filtered)
        || mk(0x7ff, NO_ID, 0) & tag == mk(kind::DELETE, 0, 0) | (mk(0, NO_ID, 0) & *filtered)
    {
        *filtered = NOOP;
        return true;
    }
    if type1(tag) == kind::SPLICE && tag_id(tag) <= tag_id(*filtered) {
        *filtered = filtered.wrapping_add(id_step(splice(tag)));
    }
    false
}

/// `lfs_tortoise_detectcycles`
pub struct Tortoise {
    pair: Pair,
    i: u32,
    period: u32,
}
impl Tortoise {
    pub fn new() -> Self {
        Tortoise { pair: NULL_PAIR, i: 1, period: 1 }
    }
    pub fn check(&mut self, dir: &Mdir) -> FsResult {
        if same_blocks(dir.tail, self.pair) {
            return Err(FsError::CORRUPT);
        }
        if self.i == self.period {
            self.pair = dir.tail;
            self.i = 0;
            self.period = self.period.wrapping_mul(2);
        }
        self.i += 1;
        Ok(())
    }
}

impl<F: Flash> Core<F> {
    /// `lfs_dir_getslice`: finds the newest tag that matches and reads its data from `goff` on. Fills the rest
    /// of `out` with zeros.
    pub fn get_slice(&mut self, dir: &Mdir, gmask: Tag, gtag: Tag, goff: u32, out: &mut [u8]) -> FsResult<Tag> {
        let mut off = dir.off;
        let mut ntag = dir.etag;
        let mut diff = 0u32;
        // A move that was not finished: the file is not here any more.
        if self.gdisk.has_move_here(dir.pair) && tag_id(gmask) != 0 {
            let moved = tag_id(self.gdisk.tag);
            if moved == tag_id(gtag) {
                return Err(FsError::NOT_FOUND);
            }
            if moved < tag_id(gtag) {
                diff = diff.wrapping_sub(id_step(1));
            }
        }
        // From the end to the start, because the newest tags are at the end.
        while off >= 4 + dsize(ntag) {
            off -= dsize(ntag);
            let tag = ntag;
            let word = self.disk.read_word(&mut self.rcache, 4, dir.pair[0], off)?;
            ntag = (u32::from_be_bytes(word) ^ tag) & !INVALID;
            let wanted = gtag.wrapping_sub(diff);
            if tag_id(gmask) != 0 && type1(tag) == kind::SPLICE && tag_id(tag) <= tag_id(wanted) {
                if tag == mk(kind::CREATE, 0, 0) | (mk(0, NO_ID, 0) & wanted) {
                    return Err(FsError::NOT_FOUND);
                }
                diff = diff.wrapping_add(id_step(splice(tag)));
            }
            if gmask & tag == gmask & gtag.wrapping_sub(diff) {
                if is_delete(tag) {
                    return Err(FsError::NOT_FOUND);
                }
                let n = tag_size(tag).min(out.len() as u32);
                let (data, rest) = out.split_at_mut(n as usize);
                self.disk.read(None, &mut self.rcache, n, dir.pair[0], (off + 4).wrapping_add(goff), data)?;
                rest.fill(0);
                return Ok(tag.wrapping_add(diff));
            }
        }
        Err(FsError::NOT_FOUND)
    }
    /// `lfs_dir_get`: `out` has the size in `gtag`.
    pub fn get(&mut self, dir: &Mdir, gmask: Tag, gtag: Tag, out: &mut [u8]) -> FsResult<Tag> {
        self.get_slice(dir, gmask, gtag, 0, out)
    }
    /// The pair of blocks of a directory entry.
    pub fn get_pair(&mut self, dir: &Mdir, id: u16) -> FsResult<Pair> {
        let mut data = [0; 8];
        self.get(dir, mk(0x700, NO_ID, 0), mk(kind::STRUCT, id, 8), &mut data)?;
        Ok(words(data))
    }
    /// `lfs_dir_getread`: reads inline data of a file through its cache.
    #[allow(clippy::too_many_arguments)]
    pub fn get_read(
        &mut self,
        dir: &Mdir,
        cache: &mut Cache,
        hint: u32,
        gmask: Tag,
        gtag: Tag,
        mut off: u32,
        mut data: &mut [u8],
    ) -> FsResult {
        if off.wrapping_add(data.len() as u32) > BLOCK_SIZE {
            return Err(FsError::CORRUPT);
        }
        while !data.is_empty() {
            if let Ok(n) = cache.take(INLINE, off, data) {
                off += n;
                data = &mut data[n as usize..];
                continue;
            }
            cache.block = INLINE;
            cache.off = align_down(off, UNIT);
            cache.size = align_up(off.wrapping_add(hint), UNIT).min(CACHE_SIZE);
            let size = cache.size as usize;
            self.get_slice(dir, gmask, gtag, cache.off, &mut cache.data[..size])?;
            // The original would loop forever on a file whose size is wrong.
            ensure!(off < cache.off + cache.size);
        }
        Ok(())
    }

    /// Whether the data of a tag is what `fetch_match` looks for.
    fn matches(&mut self, tag: Tag, wanted: Match, block: u32, off: u32) -> FsResult<Ordering> {
        match wanted {
            Match::Nothing => Err(FsError::BROKEN),
            // `lfs_dir_find_match`
            Match::Name(name) => {
                let (size, len) = (tag_size(tag), name.len() as u32);
                let n = size.min(len);
                let order = self.disk.compare(&mut self.rcache, n, block, off, &name[..n as usize])?;
                Ok(order.then(if len < size { Ordering::Less } else { len.cmp(&size) }))
            }
            // `lfs_fs_parent_match`
            Match::Child(pair) => {
                let mut child = [0; 8];
                self.disk.read(Some(&self.pcache), &mut self.rcache, BLOCK_SIZE, block, off, &mut child)?;
                Ok(if overlap(words(child), pair) { Ordering::Equal } else { Ordering::Less })
            }
        }
    }

    /// `lfs_dir_fetchmatch`: reads the last good commit of `pair` into `dir` and looks for a tag on the way.
    /// Returns the tag, 0 if it is not there and would be after this block, or `NOT_FOUND` if it would be inside
    /// this block. `id` is where it is or would be.
    pub fn fetch_match(
        &mut self,
        dir: &mut Mdir,
        pair: Pair,
        fmask: Tag,
        ftag: Tag,
        id: &mut u16,
        wanted: Match,
    ) -> FsResult<Tag> {
        const NONE: Tag = u32::MAX;
        let mut best = NONE;
        let count = self.disk.block_count;
        if count != 0 && (pair[0] >= count || pair[1] >= count) {
            return Err(FsError::CORRUPT);
        }
        // The block with the newer revision comes first.
        let mut revs = [0u32; 2];
        let mut r = 0;
        for i in 0..2 {
            match self.disk.read_word(&mut self.rcache, 4, pair[i], 0) {
                Ok(word) => {
                    revs[i] = u32::from_le_bytes(word);
                    if (revs[i].wrapping_sub(revs[1 - i]) as i32) > 0 {
                        r = i;
                    }
                }
                Err(FsError::CORRUPT) => {}
                Err(e) => return Err(e),
            }
        }
        dir.pair = [pair[r], pair[1 - r]];
        dir.rev = revs[r];
        dir.off = 0;
        for _ in 0..2 {
            let mut off = 0u32;
            let mut ptag: Tag = u32::MAX;
            let mut temp_count = 0u16;
            let mut temp_tail = NULL_PAIR;
            let mut temp_split = false;
            let mut temp_best = best;
            let mut maybe_erased = false;
            let mut fcrc = None;
            let mut sum = crc(!0, &dir.rev.to_le_bytes());
            // A read error that means a bad block ends the log here. Other errors end everything.
            macro_rules! or_stop {
                ($result:expr) => {
                    match $result {
                        Ok(value) => value,
                        Err(FsError::CORRUPT) => break,
                        Err(e) => return Err(e),
                    }
                };
            }
            loop {
                off += dsize(ptag);
                let word = or_stop!(self.disk.read_word(&mut self.rcache, BLOCK_SIZE, dir.pair[0], off));
                sum = crc(sum, &word);
                let tag = u32::from_be_bytes(word) ^ ptag;
                if !is_valid(tag) {
                    // Only an end after a complete commit may be followed by erased flash.
                    maybe_erased = type2(ptag) == kind::CCRC;
                    break;
                }
                if off + dsize(tag) > BLOCK_SIZE {
                    break;
                }
                ptag = tag;
                if type2(tag) == kind::CCRC {
                    let word = or_stop!(self.disk.read_word(&mut self.rcache, BLOCK_SIZE, dir.pair[0], off + 4));
                    if sum != u32::from_le_bytes(word) {
                        break;
                    }
                    // This bit tells the valid bit of the next tag.
                    ptag ^= (chunk(tag) & 1) << 31;
                    self.seed = crc(self.seed, &sum.to_le_bytes());
                    best = temp_best;
                    dir.off = off + dsize(tag);
                    dir.etag = ptag;
                    dir.count = temp_count;
                    dir.tail = temp_tail;
                    dir.split = temp_split;
                    sum = !0;
                    continue;
                }
                let size = dsize(tag) - 4;
                or_stop!(self.disk.sum(&mut self.rcache, BLOCK_SIZE, dir.pair[0], off + 4, size, &mut sum));
                if type1(tag) == kind::NAME {
                    temp_count = temp_count.max(tag_id(tag) + 1);
                } else if type1(tag) == kind::SPLICE {
                    temp_count = temp_count.wrapping_add(splice(tag) as u16);
                    if tag == mk(kind::DELETE, 0, 0) | (mk(0, NO_ID, 0) & temp_best) {
                        temp_best |= INVALID;
                    } else if temp_best != NONE && tag_id(tag) <= tag_id(temp_best) {
                        temp_best = temp_best.wrapping_add(id_step(splice(tag)));
                    }
                } else if type1(tag) == kind::TAIL {
                    temp_split = chunk(tag) & 1 != 0;
                    let mut data = [0; 8];
                    let rcache = &mut self.rcache;
                    or_stop!(self.disk.read(None, rcache, BLOCK_SIZE, dir.pair[0], off + 4, &mut data));
                    temp_tail = words(data);
                } else if type3(tag) == kind::FCRC {
                    let mut data = [0; 8];
                    let rcache = &mut self.rcache;
                    or_stop!(self.disk.read(None, rcache, BLOCK_SIZE, dir.pair[0], off + 4, &mut data));
                    fcrc = Some(words(data));
                }
                if fmask & tag == fmask & ftag {
                    let order = or_stop!(self.matches(tag, wanted, dir.pair[0], off + 4));
                    if order.is_eq() {
                        temp_best = tag;
                    } else if mk(0x7ff, NO_ID, 0) & tag == mk(0x7ff, NO_ID, 0) & temp_best {
                        // An older version of this tag matched, but not this one.
                        temp_best = NONE;
                    } else if order.is_gt() && tag_id(tag) <= tag_id(temp_best) {
                        // Remember where the name would be.
                        temp_best = tag | INVALID;
                    }
                }
            }
            if dir.off == 0 {
                // No commit at all, so try the other block.
                dir.pair = [dir.pair[1], dir.pair[0]];
                dir.rev = revs[1 - r];
                continue;
            }
            // The space behind the commit can only be used if it still is as the commit saw it.
            dir.erased = false;
            if maybe_erased
                && dir.off.is_multiple_of(UNIT)
                && let Some([size, expected]) = fcrc
            {
                let mut sum = !0;
                match self.disk.sum(&mut self.rcache, BLOCK_SIZE, dir.pair[0], dir.off, size, &mut sum) {
                    Ok(()) | Err(FsError::CORRUPT) => dir.erased = sum == expected,
                    Err(e) => return Err(e),
                }
            }
            if self.gdisk.has_move_here(dir.pair) {
                let moved = tag_id(self.gdisk.tag);
                if moved == tag_id(best) {
                    best |= INVALID;
                } else if best != NONE && moved < tag_id(best) {
                    best = best.wrapping_sub(id_step(1));
                }
            }
            *id = tag_id(best).min(dir.count);
            return if is_valid(best) {
                Ok(best)
            } else if tag_id(best) < dir.count {
                Err(FsError::NOT_FOUND)
            } else {
                Ok(0)
            };
        }
        Err(FsError::CORRUPT)
    }
    /// `lfs_dir_fetch`
    pub fn fetch(&mut self, pair: Pair) -> FsResult<Mdir> {
        let mut dir = Mdir::START;
        match self.fetch_match(&mut dir, pair, u32::MAX, u32::MAX, &mut 0, Match::Nothing) {
            Ok(_) => Ok(dir),
            Err(e) => Err(e),
        }
    }
    /// `lfs_dir_getgstate`: the share of this directory in the global state.
    pub fn global_share(&mut self, dir: &Mdir) -> FsResult<Global> {
        let mut data = [0; 12];
        match self.get(dir, mk(0x7ff, 0, 0), mk(kind::MOVE_STATE, 0, 12), &mut data) {
            Ok(_) => {
                let [a, b, c, d, pair @ ..] = data;
                Ok(Global { tag: u32::from_le_bytes([a, b, c, d]), pair: words(pair) })
            }
            Err(FsError::NOT_FOUND) => Ok(Global::default()),
            Err(e) => Err(e),
        }
    }

    /// `lfs_dir_find`: follows `path` and leaves its last name in it. `dir` is the directory of that name, `id`
    /// as in `fetch_match`. The root has the id `NO_ID`.
    pub fn find(&mut self, dir: &mut Mdir, path: &mut &[u8], id: &mut u16) -> FsResult<Tag> {
        fn skip_slashes(name: &[u8]) -> &[u8] {
            &name[name.iter().take_while(|c| **c == b'/').count()..]
        }
        let mut name = *path;
        let mut tag = mk(kind::DIR, NO_ID, 0);
        dir.tail = self.root;
        if name.is_empty() {
            return Err(FsError::INVALID);
        }
        'name: loop {
            // Slashes after a file are an error that shows up below.
            if type3(tag) == kind::DIR {
                name = skip_slashes(name);
            }
            let len = name_len(name);
            if &name[..len] == b"." {
                name = &name[len..];
                continue;
            }
            if &name[..len] == b".." {
                return Err(FsError::INVALID);
            }
            // Skip a name that a later ".." cancels.
            let mut suffix = &name[len..];
            let mut depth = 1;
            loop {
                suffix = skip_slashes(suffix);
                let n = name_len(suffix);
                if n == 0 {
                    break;
                }
                if &suffix[..n] == b".." {
                    depth -= 1;
                    if depth == 0 {
                        name = &suffix[n..];
                        continue 'name;
                    }
                } else if &suffix[..n] != b"." {
                    depth += 1;
                }
                suffix = &suffix[n..];
            }
            if name.is_empty() {
                return Ok(tag);
            }
            *path = name;
            if type3(tag) != kind::DIR {
                return Err(FsError::NOT_DIR);
            }
            if tag_id(tag) != NO_ID {
                dir.tail = self.get_pair(dir, tag_id(tag))?;
            }
            loop {
                let wanted = Match::Name(&name[..len]);
                let pair = dir.tail;
                let size = len as u32;
                tag = self.fetch_match(dir, pair, mk(0x780, 0, 0), mk(kind::NAME, 0, size), id, wanted)?;
                if tag != 0 {
                    break;
                }
                if !dir.split {
                    return Err(FsError::NOT_FOUND);
                }
            }
            name = &name[len..];
        }
    }

    /// `lfs_fs_pred`: the directory whose tail is `pair`. `None` if there is none.
    pub fn predecessor(&mut self, pair: Pair) -> FsResult<Option<Mdir>> {
        let mut dir = Mdir::START;
        let mut tortoise = Tortoise::new();
        while !is_null(dir.tail) {
            tortoise.check(&dir)?;
            if overlap(dir.tail, pair) {
                return Ok(Some(dir));
            }
            dir = self.fetch(dir.tail)?;
        }
        Ok(None)
    }
    /// `lfs_fs_parent`: the directory with the entry of the directory `pair`, and the tag of that entry.
    pub fn parent(&mut self, pair: Pair) -> FsResult<Option<(Mdir, Tag)>> {
        let mut dir = Mdir::START;
        let mut tortoise = Tortoise::new();
        while !is_null(dir.tail) {
            tortoise.check(&dir)?;
            let (tail, mask, wanted) = (dir.tail, mk(0x7ff, 0, 0x3ff), mk(kind::DIR_STRUCT, 0, 8));
            match self.fetch_match(&mut dir, tail, mask, wanted, &mut 0, Match::Child(pair)) {
                Ok(0) | Err(FsError::NOT_FOUND) => {}
                Ok(tag) => return Ok(Some((dir, tag))),
                Err(e) => return Err(e),
            }
        }
        Ok(None)
    }

    // Commits

    /// `lfs_dir_commitprog`
    fn commit_bytes(&mut self, commit: &mut Commit, data: &[u8]) -> FsResult {
        self.disk.write(&mut self.pcache, &mut self.rcache, false, commit.block, commit.off, data)?;
        commit.crc = crc(commit.crc, data);
        commit.off += data.len() as u32;
        Ok(())
    }
    /// `lfs_dir_commitattr`
    fn commit_tag(&mut self, commit: &mut Commit, tag: Tag, data: Data) -> FsResult {
        let size = dsize(tag);
        if commit.off + size > commit.end {
            return Err(FsError::NO_SPACE);
        }
        self.commit_bytes(commit, &((tag & !INVALID) ^ commit.ptag).to_be_bytes())?;
        match data {
            Data::Bytes(data) => {
                ensure!(data.len() as u32 == size - 4);
                self.commit_bytes(commit, data)?;
            }
            Data::Disk { block, off } => {
                for i in 0..size - 4 {
                    // A copy byte by byte. The caches make it fast.
                    let mut byte = [0];
                    self.disk.read(None, &mut self.rcache, size - 4 - i, block, off.wrapping_add(i), &mut byte)?;
                    self.commit_bytes(commit, &byte)?;
                }
            }
            _ => ensure!(size == 4),
        }
        commit.ptag = tag & !INVALID;
        Ok(())
    }
    /// `lfs_dir_commitcrc`: ends the commit and checks it.
    fn commit_crc(&mut self, commit: &mut Commit) -> FsResult {
        // Room for the forward CRC (3 words) and the CRC (2 words), then padding up to the next write unit.
        let end = align_up((commit.off + 20).min(BLOCK_SIZE), UNIT);
        let mut first = None;
        while commit.off < end {
            let mut noff = (end - (commit.off + 4)).min(0x3fe) + commit.off + 4;
            if noff < end {
                // Too long for one tag.
                noff = noff.min(end - 20);
            }
            let mut next = [0xff];
            if noff >= end && noff <= BLOCK_SIZE - UNIT {
                match self.disk.read(None, &mut self.rcache, UNIT, commit.block, noff, &mut next) {
                    Ok(()) | Err(FsError::CORRUPT) => {}
                    Err(e) => return Err(e),
                }
                // The CRC of the unit behind the commit shows later whether something was written there.
                let mut sum = !0;
                match self.disk.sum(&mut self.rcache, UNIT, commit.block, noff, UNIT, &mut sum) {
                    Ok(()) | Err(FsError::CORRUPT) => {}
                    Err(e) => return Err(e),
                }
                self.commit_tag(commit, mk(kind::FCRC, NO_ID, 8), Data::Bytes(&bytes([UNIT, sum])))?;
            }
            // The valid bit of the next tag must differ from what is in flash there now.
            let flip = !next[0] as u32 >> 7;
            let tag = mk(kind::CCRC + flip, NO_ID, noff - (commit.off + 4));
            let word = (tag ^ commit.ptag).to_be_bytes();
            commit.crc = crc(commit.crc, &word);
            let mut data = [0; 8];
            data[..4].copy_from_slice(&word);
            data[4..].copy_from_slice(&commit.crc.to_le_bytes());
            self.disk.write(&mut self.pcache, &mut self.rcache, false, commit.block, commit.off, &data)?;
            first.get_or_insert((commit.off + 4, commit.crc));
            commit.off = noff;
            commit.ptag = tag ^ (flip << 31);
            commit.crc = !0;
            // The padding is not written, so the cache cannot know that it is complete.
            if noff >= end || noff >= self.pcache.off.wrapping_add(CACHE_SIZE) {
                self.disk.sync(&mut self.pcache, &mut self.rcache)?;
            }
        }
        let (off, expected) = first.unwrap_or((commit.off, !0));
        let mut sum = !0;
        self.disk.sum(&mut self.rcache, off + 4, commit.block, commit.begin, off - commit.begin, &mut sum)?;
        if sum != expected {
            return Err(FsError::CORRUPT);
        }
        self.disk.sum(&mut self.rcache, 4, commit.block, off, 4, &mut sum)?;
        if sum != 0 { Err(FsError::CORRUPT) } else { Ok(()) }
    }

    fn output(&mut self, output: &mut Output, tag: Tag, data: Data) -> FsResult {
        match output {
            // `lfs_dir_commit_size`
            Output::Size(size) => {
                *size += dsize(tag);
                Ok(())
            }
            Output::Commit(commit) => self.commit_tag(commit, tag, data),
        }
    }
    /// `lfs_dir_traverse`: gives all tags of `level.dir` and then `level.attrs` that no later tag replaces to
    /// `output`.
    fn traverse<'a>(&mut self, start: Level<'a>, output: &mut Output) -> FsResult {
        let mut now = start;
        let mut stack = [start; 2];
        let mut depth = 0;
        let mut popped = false;
        loop {
            // Whether this level is done.
            let mut done = false;
            if !popped {
                if now.off + dsize(now.ptag) < now.dir.off {
                    now.off += dsize(now.ptag);
                    let word = self.disk.read_word(&mut self.rcache, 4, now.dir.pair[0], now.off)?;
                    now.tag = (u32::from_be_bytes(word) ^ now.ptag) | INVALID;
                    now.data = Data::Disk { block: now.dir.pair[0], off: now.off + 4 };
                    now.ptag = now.tag;
                } else if let Some((first, rest)) = now.attrs.split_first() {
                    (now.tag, now.data) = *first;
                    now.attrs = rest;
                } else {
                    done = true;
                }
                if !done {
                    let mask = mk(0x7ff, 0, 0);
                    if mask & now.tmask & now.tag != mask & now.tmask & now.ttag {
                        continue;
                    }
                    if tag_id(now.tmask) != 0 {
                        // Look for later tags that replace this one, then go on with it below.
                        ensure!(depth < stack.len());
                        stack[depth] = now;
                        depth += 1;
                        now = Level { tmask: 0, ttag: 0, begin: 0, end: 0, diff: 0, filter: true, ..now };
                        continue;
                    }
                }
            }
            popped = false;
            let (tag, id) = (now.tag, tag_id(now.tag));
            if done || tag_id(now.tmask) != 0 && !(now.begin..now.end).contains(&id) {
                // Nothing to do for this tag.
            } else if type3(tag) == kind::FROM_NOOP {
                // Replaced.
            } else if type3(tag) == kind::FROM_MOVE {
                if now.filter {
                    continue;
                }
                let Data::Move(dir) = now.data else { return Err(FsError::BROKEN) };
                ensure!(depth < stack.len());
                stack[depth] = Level { tag: NOOP, data: Data::None, ..now };
                depth += 1;
                let from = tag_size(tag) as u16;
                now = Level {
                    dir,
                    off: 0,
                    ptag: u32::MAX,
                    attrs: &[],
                    tmask: mk(0x600, NO_ID, 0),
                    ttag: mk(kind::STRUCT, 0, 0),
                    begin: from,
                    end: from + 1,
                    diff: (id.wrapping_sub(from) as i16).wrapping_add(now.diff),
                    ..now
                };
            } else if type3(tag) == kind::FROM_USER_ATTRS {
                let Data::UserAttrs(attrs) = now.data else { return Err(FsError::BROKEN) };
                for (name, value) in attrs {
                    let id = id.wrapping_add_signed(now.diff);
                    let tag = mk(kind::USER_ATTR + *name as u32, id, value.len() as u32);
                    if !now.filter {
                        self.output(output, tag, Data::Bytes(value))?;
                    } else if filter(&mut stack[depth - 1].tag, tag) {
                        // The original ends only the loop over the attributes here.
                        break;
                    }
                }
            } else {
                let tag = tag.wrapping_add(id_step(now.diff as i32));
                if !now.filter {
                    self.output(output, tag, now.data)?;
                } else {
                    done = filter(&mut stack[depth - 1].tag, tag);
                }
            }
            if done {
                if depth == 0 {
                    return Ok(());
                }
                depth -= 1;
                now = stack[depth];
                popped = true;
            }
        }
    }
}

/// `lfs_dir_needsrelocation`: moves a directory after a number of erases, to spread the wear.
fn is_tired(dir: &Mdir) -> bool {
    const CYCLES: u32 = (BLOCK_CYCLES + 1) | 1;
    dir.rev.wrapping_add(1).is_multiple_of(CYCLES)
}

impl<F: Flash> Lfs<F> {
    /// `lfs_dir_alloc`: a new pair of blocks. Nothing is written yet.
    pub fn alloc_dir(&mut self) -> FsResult<Mdir> {
        // Block 1 first, because the first commit goes to the second one.
        let second = self.alloc()?;
        let first = self.alloc()?;
        let mut dir = Mdir { pair: [first, second], off: 4, etag: u32::MAX, tail: NULL_PAIR, ..Mdir::START };
        // Go on from the old revision, so old data in the other block never looks newer.
        match self.core.disk.read_word(&mut self.core.rcache, 4, first, 0) {
            Ok(word) => dir.rev = u32::from_le_bytes(word),
            Err(FsError::CORRUPT) => {}
            Err(e) => return Err(e),
        }
        dir.rev = align_up(dir.rev, (BLOCK_CYCLES + 1) | 1);
        Ok(dir)
    }
    /// `lfs_dir_drop`: takes `tail` out of the list of directories.
    pub fn drop_dir(&mut self, dir: &mut Mdir, tail: &Mdir) -> FsResult {
        let share = self.core.global_share(tail)?;
        self.core.gdelta = self.core.gdelta.xor(share);
        self.commit(dir, None, &[(mk(kind::TAIL + tail.split as u32, NO_ID, 8), Data::Bytes(&bytes(tail.tail)))])
    }
    /// `lfs_dir_split`: moves the files from `split` on to a new pair of blocks behind `dir`.
    fn split(&mut self, dir: &mut Mdir, attrs: &[Attr], source: &Mdir, split: u16, end: u16) -> FsResult {
        let mut tail = self.alloc_dir()?;
        tail.split = dir.split;
        tail.tail = dir.tail;
        self.compact(&mut tail, attrs, source, split, end)?;
        dir.tail = tail.pair;
        dir.split = true;
        if overlap(dir.pair, self.core.root) && split == 0 {
            self.core.root = tail.pair;
        }
        Ok(())
    }

    /// First part of `lfs_dir_compact`: all tags that still matter go to the second block.
    fn write_compacted(&mut self, dir: &Mdir, attrs: &[Attr], source: &Mdir, begin: u16, end: u16) -> FsResult<Commit> {
        let core = &mut self.core;
        core.disk.erase(dir.pair[1])?;
        let mut commit = Commit::new(dir.pair[1], 0, u32::MAX);
        core.commit_bytes(&mut commit, &dir.rev.to_le_bytes())?;
        let mut output = Output::Commit(commit);
        let level = Level {
            dir: source,
            off: 0,
            ptag: u32::MAX,
            attrs,
            tmask: mk(0x400, NO_ID, 0),
            ttag: mk(kind::NAME, 0, 0),
            begin,
            end,
            diff: (begin as i16).wrapping_neg(),
            filter: false,
            tag: 0,
            data: Data::None,
        };
        core.traverse(level, &mut output)?;
        let Output::Commit(mut commit) = output else { return Err(FsError::BROKEN) };
        if !is_null(dir.tail) {
            let tag = mk(kind::TAIL + dir.split as u32, NO_ID, 8);
            core.commit_tag(&mut commit, tag, Data::Bytes(&bytes(dir.tail)))?;
        }
        Ok(commit)
    }
    /// `lfs_dir_compact`: rewrites the files `begin..end` of `source` as `dir`. Returns whether `dir` got a new
    /// block, so that its parent has to be changed.
    fn compact(&mut self, dir: &mut Mdir, attrs: &[Attr], source: &Mdir, begin: u16, end: u16) -> FsResult<bool> {
        let is_superblock = overlap(dir.pair, [0, 1]);
        let mut relocated = false;
        let mut tired = is_tired(dir);
        dir.rev = dir.rev.wrapping_add(1);
        let mut relocate = tired && !is_superblock;
        loop {
            if !relocate {
                let result = self.write_compacted(dir, attrs, source, begin, end).and_then(|mut commit| {
                    // The global state goes along, unless the parent will write it.
                    let core = &mut self.core;
                    let mut delta = core.gdelta;
                    if !relocated {
                        delta = delta.xor(core.gdisk).xor(core.gstate);
                    }
                    delta.tag &= !mk(0, 0, 0x3ff);
                    // `CORRUPT` here is not about the new block. It cannot happen, see `Disk::read`.
                    delta = delta.xor(core.global_share(dir)?);
                    if delta != Global::default() {
                        let tag = mk(kind::MOVE_STATE, NO_ID, 12);
                        core.commit_tag(&mut commit, tag, Data::Bytes(&delta.to_bytes()))?;
                    }
                    core.commit_crc(&mut commit)?;
                    Ok(commit)
                });
                match result {
                    Ok(commit) => {
                        ensure!(commit.off.is_multiple_of(UNIT));
                        dir.pair = [dir.pair[1], dir.pair[0]];
                        dir.count = end.wrapping_sub(begin);
                        dir.off = commit.off;
                        dir.etag = commit.ptag;
                        self.core.gdelta = Global::default();
                        if !relocated {
                            self.core.gdisk = self.core.gstate;
                        }
                        return Ok(relocated);
                    }
                    Err(FsError::CORRUPT) => {}
                    Err(e) => return Err(e),
                }
            }
            // The block is worn or bad, so take another one.
            relocate = false;
            relocated = true;
            self.core.pcache.drop();
            if is_superblock {
                return Err(FsError::NO_SPACE);
            }
            match self.alloc() {
                Ok(block) => dir.pair[1] = block,
                Err(FsError::NO_SPACE) if tired => {}
                Err(e) => return Err(e),
            }
            tired = false;
        }
    }
    /// `lfs_dir_splittingcompact`
    fn splitting_compact(&mut self, dir: &mut Mdir, attrs: &[Attr]) -> FsResult<bool> {
        let source = *dir;
        let (begin, mut end) = (0u16, dir.count);
        loop {
            // Halve until it leaves half a block free. Searching from the end keeps the start full.
            let mut split = begin;
            while end - split > 1 {
                let mut output = Output::Size(0);
                let level = Level {
                    dir: &source,
                    off: 0,
                    ptag: u32::MAX,
                    attrs,
                    tmask: mk(0x400, NO_ID, 0),
                    ttag: mk(kind::NAME, 0, 0),
                    begin: split,
                    end,
                    diff: (split as i16).wrapping_neg(),
                    filter: false,
                    tag: 0,
                    data: Data::None,
                };
                self.core.traverse(level, &mut output)?;
                let Output::Size(size) = output else { return Err(FsError::BROKEN) };
                if end - split < 0xff && size <= (BLOCK_SIZE - 40).min(align_up(BLOCK_SIZE / 2, UNIT)) {
                    break;
                }
                split += (end - split) / 2;
            }
            if split == begin {
                break;
            }
            match self.split(dir, attrs, &source, split, end) {
                Ok(()) => end = split,
                // It may still fit into the old blocks.
                Err(FsError::NO_SPACE) => break,
                Err(e) => return Err(e),
            }
        }
        if is_tired(dir) && overlap(dir.pair, [0, 1]) {
            // The superblock cannot move. So give the files of the root their own blocks, if there is space.
            let used = self.size()?;
            let count = self.core.disk.block_count;
            if count.wrapping_sub(used) > count / 8 {
                match self.split(dir, attrs, &source, begin, end) {
                    Ok(()) => end = 1,
                    Err(FsError::NO_SPACE) => {}
                    Err(e) => return Err(e),
                }
            }
        }
        self.compact(dir, attrs, &source, begin, end)
    }

    /// Appends the changes to the block of `dir`. `false` if they do not fit or cannot be written.
    fn append(&mut self, dir: &mut Mdir, attrs: &[Attr]) -> FsResult<bool> {
        macro_rules! or_compact {
            ($result:expr) => {
                match $result {
                    Err(FsError::NO_SPACE | FsError::CORRUPT) => return Ok(false),
                    other => other?,
                }
            };
        }
        let core = &mut self.core;
        let mut output = Output::Commit(Commit::new(dir.pair[0], dir.off, dir.etag));
        let level = Level {
            dir,
            off: dir.off,
            ptag: dir.etag,
            attrs,
            tmask: 0,
            ttag: 0,
            begin: 0,
            end: 0,
            diff: 0,
            filter: false,
            tag: 0,
            data: Data::None,
        };
        or_compact!(core.traverse(level, &mut output));
        let Output::Commit(mut commit) = output else { return Err(FsError::BROKEN) };
        let mut delta = core.gstate.xor(core.gdisk).xor(core.gdelta);
        delta.tag &= !mk(0, 0, 0x3ff);
        if delta != Global::default() {
            delta = delta.xor(core.global_share(dir)?);
            let tag = mk(kind::MOVE_STATE, NO_ID, 12);
            or_compact!(core.commit_tag(&mut commit, tag, Data::Bytes(&delta.to_bytes())));
        }
        or_compact!(core.commit_crc(&mut commit));
        ensure!(commit.off.is_multiple_of(UNIT));
        dir.off = commit.off;
        dir.etag = commit.ptag;
        core.gdisk = core.gstate;
        core.gdelta = Global::default();
        Ok(true)
    }
    /// `lfs_dir_relocatingcommit`: `old` is the pair before the commit, `own` the handle that `dir` belongs to.
    /// `before` gets the predecessor if the state is `Dropped`.
    fn relocating_commit(
        &mut self,
        dir: &mut Mdir,
        old: Pair,
        own: Option<usize>,
        attrs: &[Attr],
        before: Option<&mut Mdir>,
    ) -> FsResult<State> {
        let mut has_delete = false;
        for (tag, data) in attrs {
            if type3(*tag) == kind::CREATE {
                dir.count += 1;
            } else if type3(*tag) == kind::DELETE {
                ensure!(dir.count > 0);
                dir.count -= 1;
                has_delete = true;
            } else if type1(*tag) == kind::TAIL {
                let Data::Bytes(tail) = data else { return Err(FsError::BROKEN) };
                dir.tail = words((*tail).try_into().map_err(|_| FsError::BROKEN)?);
                dir.split = chunk(*tag) & 1 != 0;
            }
        }
        let mut dropped = false;
        if has_delete && dir.count == 0 {
            let Some(before) = before else { return Err(FsError::BROKEN) };
            if let Some(found) = self.core.predecessor(dir.pair)? {
                *before = found;
                dropped = found.split;
            }
        }
        let state = if dropped {
            State::Dropped
        } else if dir.erased && dir.count < 0xff && self.append(dir, attrs)? {
            State::Done
        } else {
            self.core.pcache.drop();
            if self.splitting_compact(dir, attrs)? { State::Relocated } else { State::Done }
        };

        // Open files follow their directory entries.
        for i in 0..self.open.len() {
            let Some(open) = &mut self.open[i] else { continue };
            if !overlap(open.dir.pair, old) {
                continue;
            }
            open.dir = *dir;
            if own != Some(i) {
                for (tag, _) in attrs {
                    if type3(*tag) == kind::DELETE && open.id == tag_id(*tag) {
                        open.dir.pair = NULL_PAIR;
                    } else if type3(*tag) == kind::DELETE && open.id > tag_id(*tag) {
                        open.id -= 1;
                    } else if type3(*tag) == kind::CREATE && open.id >= tag_id(*tag) {
                        open.id += 1;
                    }
                }
            }
            while open.id >= open.dir.count && open.dir.split {
                // After an expansion of the superblock the ids stay.
                if !overlap(open.dir.tail, self.core.root) {
                    open.id -= open.dir.count;
                }
                open.dir = self.core.fetch(open.dir.tail)?;
            }
        }
        Ok(state)
    }
    /// `lfs_dir_orphaningcommit`: commits and then corrects the parents of blocks that moved. Returns whether
    /// that left wrong entries behind.
    ///
    /// The original first moves large inline files out of their directory. Here a file with more than one cache
    /// is never inline.
    pub fn orphaning_commit(&mut self, dir: &mut Mdir, own: Option<usize>, attrs: &[Attr]) -> FsResult<bool> {
        let mut lpair = dir.pair;
        let mut ldir = *dir;
        let mut pdir = Mdir::START;
        let mut state = self.relocating_commit(&mut ldir, lpair, own, attrs, Some(&mut pdir))?;
        // An open file may have moved to another block already.
        match own.and_then(|i| self.open[i].as_mut()) {
            Some(open) => {
                if overlap(open.dir.pair, lpair) {
                    open.dir = ldir;
                }
                *dir = open.dir;
            }
            None => *dir = ldir,
        }
        if state == State::Dropped {
            let share = self.core.global_share(dir)?;
            self.core.gdelta = self.core.gdelta.xor(share);
            lpair = pdir.pair;
            let tail = (mk(kind::TAIL + dir.split as u32, NO_ID, 8), Data::Bytes(&bytes(dir.tail)));
            state = self.relocating_commit(&mut pdir, lpair, None, &[tail], None)?;
            ldir = pdir;
        }
        let mut orphans = false;
        while state == State::Relocated {
            state = State::Done;
            if overlap(lpair, self.core.root) {
                self.core.root = ldir.pair;
            }
            for open in self.open.iter_mut().flatten() {
                if overlap(lpair, open.dir.pair) {
                    open.dir.pair = ldir.pair;
                }
            }
            // The entry in the parent.
            let parent = self.core.parent(lpair)?;
            let has_parent = parent.is_some();
            if let Some((parent, mut tag)) = parent {
                pdir = parent;
                self.prepare_orphans(1)?;
                let moved = self.take_move(&pdir);
                if moved < tag_id(tag) {
                    tag -= id_step(1);
                }
                let ppair = pdir.pair;
                let attrs = [
                    (mk_if(moved != NO_ID, kind::DELETE, moved, 0), Data::None),
                    (tag, Data::Bytes(&bytes(ldir.pair))),
                ];
                state = self.relocating_commit(&mut pdir, ppair, None, &attrs, None)?;
                if state == State::Relocated {
                    lpair = ppair;
                    ldir = pdir;
                    orphans = true;
                    continue;
                }
            }
            // The tail of the directory before it.
            let before = self.core.predecessor(lpair)?;
            ensure!(!has_parent || before.is_some());
            if let Some(before) = before {
                pdir = before;
                if self.core.gstate.has_orphans() {
                    self.prepare_orphans(-(has_parent as i32))?;
                }
                let moved = self.take_move(&pdir);
                lpair = pdir.pair;
                let attrs = [
                    (mk_if(moved != NO_ID, kind::DELETE, moved, 0), Data::None),
                    (mk(kind::TAIL + pdir.split as u32, NO_ID, 8), Data::Bytes(&bytes(ldir.pair))),
                ];
                state = self.relocating_commit(&mut pdir, lpair, None, &attrs, None)?;
                ldir = pdir;
            }
        }
        Ok(orphans)
    }
    /// `lfs_dir_commit`
    pub fn commit(&mut self, dir: &mut Mdir, own: Option<usize>, attrs: &[Attr]) -> FsResult {
        if self.orphaning_commit(dir, own, attrs)? {
            self.remove_orphans(false)?;
        }
        Ok(())
    }

    // Repairs after a power loss

    /// `lfs_fs_preporphans`
    pub fn prepare_orphans(&mut self, change: i32) -> FsResult {
        let tag = &mut self.core.gstate.tag;
        ensure!(tag_size(*tag) > 0 || change >= 0);
        ensure!(tag_size(*tag) < 0x1ff || change <= 0);
        *tag = tag.wrapping_add_signed(change);
        *tag = (*tag & !INVALID) | (((tag_size(*tag) != 0) as u32) << 31);
        Ok(())
    }
    /// `lfs_fs_prepmove`: `None` when the move is complete.
    pub fn prepare_move(&mut self, from: Option<(u16, Pair)>) {
        let global = &mut self.core.gstate;
        let (tag, pair) = from.map_or((0, [0, 0]), |(id, pair)| (mk(kind::DELETE, id, 0), pair));
        global.tag = (global.tag & !mk(0x7ff, NO_ID, 0)) | tag;
        global.pair = pair;
    }
    /// If a move out of `dir` is not complete, its id. The caller completes it in its commit.
    fn take_move(&mut self, dir: &Mdir) -> u16 {
        if !self.core.gstate.has_move_here(dir.pair) {
            return NO_ID;
        }
        let id = tag_id(self.core.gstate.tag);
        self.prepare_move(None);
        id
    }
    /// `lfs_fs_demove`: completes a move that a power loss interrupted.
    fn complete_move(&mut self) -> FsResult {
        let global = self.core.gdisk;
        if !global.has_move() {
            return Ok(());
        }
        ensure!(type3(global.tag) == kind::DELETE);
        let mut dir = self.core.fetch(global.pair)?;
        self.prepare_move(None);
        self.commit(&mut dir, None, &[(mk(kind::DELETE, tag_id(global.tag), 0), Data::None)])
    }
    /// `lfs_fs_deorphan`: removes directories without a parent from the list and corrects moved blocks.
    fn remove_orphans(&mut self, after_power_loss: bool) -> FsResult {
        if !self.core.gstate.has_orphans() {
            return Ok(());
        }
        let mut pass = 0;
        while pass < 2 {
            let mut pdir = Mdir { split: true, ..Mdir::START };
            let mut more = false;
            while !is_null(pdir.tail) {
                let dir = self.core.fetch(pdir.tail)?;
                if !pdir.split {
                    let parent = self.core.parent(pdir.tail)?;
                    if pass == 0
                        && let Some((parent, tag)) = parent
                    {
                        let mut data = [0; 8];
                        self.core.get(&parent, mk(0x7ff, NO_ID, 0), tag, &mut data)?;
                        if !same_blocks(words(data), pdir.tail) {
                            // Only one of the two entries was changed.
                            let moved = self.take_move(&pdir);
                            let attrs = [
                                (mk_if(moved != NO_ID, kind::DELETE, moved, 0), Data::None),
                                (mk(kind::SOFT_TAIL, NO_ID, 8), Data::Bytes(&data)),
                            ];
                            more |= self.orphaning_commit(&mut pdir, None, &attrs)?;
                            continue;
                        }
                    }
                    if pass == 1 && parent.is_none() && after_power_loss {
                        let share = self.core.global_share(&dir)?;
                        self.core.gdelta = self.core.gdelta.xor(share);
                        let tail = (mk(kind::TAIL + dir.split as u32, NO_ID, 8), Data::Bytes(&bytes(dir.tail)));
                        more |= self.orphaning_commit(&mut pdir, None, &[tail])?;
                        continue;
                    }
                }
                pdir = dir;
            }
            pass = if more { 0 } else { pass + 1 };
        }
        let count = self.core.gstate.orphans() as i8;
        self.prepare_orphans(-(count as i32))
    }
    /// `lfs_fs_forceconsistency`: before the first write after a mount.
    pub fn repair(&mut self) -> FsResult {
        self.update_superblock()?;
        self.complete_move()?;
        self.remove_orphans(true)
    }

    // Changes of names

    /// The directory entry `id` must be an empty directory. Returns it.
    fn empty_dir(&mut self, dir: &Mdir, id: u16) -> FsResult<Mdir> {
        let pair = self.core.get_pair(dir, id)?;
        let inner = self.core.fetch(pair)?;
        if inner.count > 0 || inner.split { Err(FsError::NOT_EMPTY) } else { Ok(inner) }
    }
    /// Takes an emptied directory out of the list, after the commit that removed its entry.
    fn finish_remove(&mut self, removed: Option<Mdir>) -> FsResult {
        if !self.core.gstate.has_orphans() {
            return Ok(());
        }
        let Some(removed) = removed else { return Err(FsError::BROKEN) };
        self.prepare_orphans(-1)?;
        let mut before = self.core.predecessor(removed.pair)?.ok_or(FsError::NOT_FOUND)?;
        self.drop_dir(&mut before, &removed)
    }
    /// `lfs_mkdir`
    pub fn make_dir(&mut self, path: &[u8]) -> FsResult {
        self.repair()?;
        let (mut cwd, mut name, mut id) = (Mdir::START, path, 0);
        match self.core.find(&mut cwd, &mut name, &mut id) {
            Err(FsError::NOT_FOUND) if is_last(name) => {}
            Ok(_) => return Err(FsError::EXISTS),
            Err(e) => return Err(e),
        }
        let name = &name[..name_len(name)];
        if name.len() as u32 > self.name_max {
            return Err(FsError::NAME_TOO_LONG);
        }
        self.checkpoint();
        let mut dir = self.alloc_dir()?;
        // Its place in the list is after the last block of the parent.
        let mut before = cwd;
        while before.split {
            before = self.core.fetch(before.tail)?;
        }
        let soft_tail = mk(kind::SOFT_TAIL, NO_ID, 8);
        self.commit(&mut dir, None, &[(soft_tail, Data::Bytes(&bytes(before.tail)))])?;
        let new = bytes(dir.pair);
        if cwd.split {
            // Two commits, so a power loss in between leaves an orphan.
            self.prepare_orphans(1)?;
            let handle = self.track(cwd);
            let result = self.commit(&mut before, None, &[(soft_tail, Data::Bytes(&new))]);
            cwd = self.untrack(handle, cwd);
            result?;
            self.prepare_orphans(-1)?;
        }
        let tail = mk_if(!cwd.split, kind::SOFT_TAIL, NO_ID, 8);
        let attrs = [
            (mk(kind::CREATE, id, 0), Data::None),
            (mk(kind::DIR, id, name.len() as u32), Data::Bytes(name)),
            (mk(kind::DIR_STRUCT, id, 8), Data::Bytes(&new)),
            (tail, if cwd.split { Data::None } else { Data::Bytes(&new) }),
        ];
        self.commit(&mut cwd, None, &attrs)
    }
    /// `lfs_remove`
    pub fn remove_entry(&mut self, path: &[u8]) -> FsResult {
        self.repair()?;
        let (mut cwd, mut name) = (Mdir::START, path);
        let tag = self.core.find(&mut cwd, &mut name, &mut 0)?;
        let id = tag_id(tag);
        if id == NO_ID {
            return Err(FsError::INVALID);
        }
        let mut removed = None;
        if type3(tag) == kind::DIR {
            removed = Some(self.empty_dir(&cwd, id)?);
            self.prepare_orphans(1)?;
        }
        let handle = removed.map(|d| self.track(d));
        let result = self.commit(&mut cwd, None, &[(mk(kind::DELETE, id, 0), Data::None)]);
        // Its blocks may have moved meanwhile.
        let removed = handle.zip(removed).map(|(h, d)| self.untrack(h, d));
        result?;
        self.finish_remove(removed)
    }
    /// `lfs_rename`
    pub fn rename_entry(&mut self, from: &[u8], to: &[u8]) -> FsResult {
        self.repair()?;
        let (mut old_dir, mut old_name) = (Mdir::START, from);
        let old_tag = self.core.find(&mut old_dir, &mut old_name, &mut 0)?;
        if tag_id(old_tag) == NO_ID {
            return Err(FsError::INVALID);
        }
        let (mut new_dir, mut name, mut id) = (Mdir::START, to, 0);
        let previous = match self.core.find(&mut new_dir, &mut name, &mut id) {
            Err(FsError::NOT_FOUND) if is_last(name) => None,
            Ok(tag) if tag_id(tag) == NO_ID => return Err(FsError::INVALID),
            Ok(tag) => Some(tag),
            Err(e) => return Err(e),
        };
        let same_pair = overlap(old_dir.pair, new_dir.pair);
        let mut old_id = tag_id(old_tag);
        let mut removed = None;
        let len = name_len(name);
        match previous {
            None => {
                if name.len() > len && type3(old_tag) != kind::DIR {
                    return Err(FsError::NOT_DIR);
                }
                if len as u32 > self.name_max {
                    return Err(FsError::NAME_TOO_LONG);
                }
                // The new entry moves the old one.
                if same_pair && id <= old_id {
                    old_id += 1;
                }
            }
            Some(tag) if type3(tag) != type3(old_tag) => {
                return Err(if type3(tag) == kind::DIR { FsError::IS_DIR } else { FsError::NOT_DIR });
            }
            Some(_) if same_pair && id == old_id => return Ok(()),
            Some(tag) if type3(tag) == kind::DIR => {
                removed = Some(self.empty_dir(&new_dir, id)?);
                self.prepare_orphans(1)?;
            }
            Some(_) => {}
        }
        if !same_pair {
            self.prepare_move(Some((old_id, old_dir.pair)));
        }
        let handle = removed.map(|d| self.track(d));
        let attrs = [
            (mk_if(previous.is_some(), kind::DELETE, id, 0), Data::None),
            (mk(kind::CREATE, id, 0), Data::None),
            (mk(type3(old_tag), id, len as u32), Data::Bytes(&name[..len])),
            (mk(kind::FROM_MOVE, id, tag_id(old_tag) as u32), Data::Move(&old_dir)),
            (mk_if(same_pair, kind::DELETE, old_id, 0), Data::None),
        ];
        let mut result = self.commit(&mut new_dir, None, &attrs);
        // The move may be complete already, if the commit had to change the old directory too.
        if result.is_ok() && !same_pair && self.core.gstate.has_move() {
            self.prepare_move(None);
            let delete = (mk(kind::DELETE, tag_id(old_tag), 0), Data::None);
            result = self.commit(&mut old_dir, None, &[delete]);
        }
        let removed = handle.zip(removed).map(|(h, d)| self.untrack(h, d));
        result?;
        self.finish_remove(removed)
    }
}
