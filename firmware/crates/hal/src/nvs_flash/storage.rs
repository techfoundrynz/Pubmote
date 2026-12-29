use super::{Flash, Stats, item::*, page::*, page_manager::PageManager};
use crate::{EspErr, EspResult};
use alloc::vec::Vec;

/// A found item: page, entry index and header.
struct Found {
    page: usize,
    index: usize,
    item: Item,
}

/// A blob index read at start-up, with the chunks seen for it.
struct BlobIndex {
    item: Item,
    size: u32,
    chunks: u8,
}
impl BlobIndex {
    fn owns(&self, chunk: &Item, end: u32) -> bool {
        let n = chunk.chunk_index();
        same_name(chunk.key(), self.item.key())
            && chunk.ns() == self.item.ns()
            && n >= self.item.chunk_start()
            && (n as u32) < end
    }
}

/// `nvs::Storage`.
pub struct Storage {
    pages: PageManager,
    namespaces: Vec<(Item, u8)>,
}

impl Storage {
    pub fn init(flash: &mut impl Flash) -> EspResult<Self> {
        let sectors = flash.size() / PAGE_SIZE as u32;
        let mut s = Storage { pages: PageManager::load(flash, sectors)?, namespaces: Vec::new() };
        let mut found = Vec::new();
        s.for_each(flash, Query { ns: NS_INDEX, ..Query::all(ty::U8) }, |item| found.push((*item, item.data()[0])));
        s.namespaces = found;
        s.remove_broken_blobs(flash);
        Ok(s)
    }

    /// Calls `f` for every match on every page. Reading also removes corrupt entries.
    fn for_each(&mut self, flash: &mut impl Flash, query: Query, mut f: impl FnMut(&Item)) {
        for &p in &self.pages.list {
            let (mut index, mut item) = (0, Item::EMPTY);
            while self.pages.pages[p].find_item(flash, query, &mut index, &mut item).is_ok() {
                f(&item);
                index += item.span();
            }
        }
    }

    /// Removes blob indexes whose chunks are incomplete, then chunks without an index.
    fn remove_broken_blobs(&mut self, flash: &mut impl Flash) {
        let mut blobs = Vec::new();
        self.for_each(flash, Query::all(ty::BLOB_IDX), |item| {
            blobs.push(BlobIndex { item: *item, size: 0, chunks: 0 })
        });
        self.for_each(flash, Query::all(ty::BLOB_DATA), |chunk| {
            let end = |b: &BlobIndex| if b.item.chunk_start() == VER_0 { VER_1 } else { VER_ANY } as u32;
            if let Some(b) = blobs.iter_mut().find(|b| b.owns(chunk, end(b))) {
                b.size = b.size.wrapping_add(chunk.var_size() as u32);
                b.chunks = b.chunks.wrapping_add(1);
            }
        });
        blobs.retain(|b| {
            let complete = b.size == b.item.blob_size() && b.chunks == b.item.chunk_count();
            if !complete {
                let query = Query::new(b.item.ns(), ty::BLOB_IDX, b.item.key()).start(b.item.chunk_start());
                for &p in &self.pages.list {
                    if self.pages.pages[p].erase_item(flash, query, true).is_ok() {
                        break;
                    }
                }
            }
            complete
        });
        for &p in &self.pages.list {
            let page = &mut self.pages.pages[p];
            let (mut index, mut item) = (0, Item::EMPTY);
            while page.find_item(flash, Query::all(ty::BLOB_DATA), &mut index, &mut item).is_ok() {
                let end = |b: &BlobIndex| b.item.chunk_start() as u32 + b.item.chunk_count() as u32;
                if !blobs.iter().any(|b| b.owns(&item, end(b))) {
                    let query = Query::new(item.ns(), item.datatype(), item.key()).chunk(item.chunk_index());
                    let _ = page.erase_item(flash, query, true);
                }
                index += item.span();
            }
        }
    }

    /// Any error on a page, also a type mismatch, only moves on to the next page.
    fn find(&mut self, flash: &mut impl Flash, query: Query) -> EspResult<Found> {
        let mut item = Item::EMPTY;
        for &page in &self.pages.list {
            let mut index = 0;
            if self.pages.pages[page].find_item(flash, query, &mut index, &mut item).is_ok() {
                return Ok(Found { page, index, item });
            }
        }
        Err(EspErr::NVS_NOT_FOUND)
    }
    fn erase_found(&mut self, flash: &mut impl Flash, found: &Found) -> EspResult {
        self.pages.pages[found.page].erase_entry_and_span(flash, found.index, false)
    }

    pub fn open_namespace(&mut self, flash: &mut impl Flash, name: &[u8], can_create: bool) -> EspResult<u8> {
        if let Some((_, index)) = self.namespaces.iter().find(|(item, _)| same_name(name, item.key())) {
            return Ok(*index);
        }
        if !can_create {
            return Err(EspErr::NVS_NOT_FOUND);
        }
        let unused = |n: &u8| !self.namespaces.iter().any(|(_, index)| index == n);
        let index = (1..255).find(unused).ok_or(EspErr::NVS_NOT_ENOUGH_SPACE)?;
        self.write_item(flash, NS_INDEX, ty::U8, name, &[index])?;
        self.namespaces.push((Item::new(NS_INDEX, ty::U8, 1, name, CHUNK_ANY), index));
        Ok(index)
    }

    fn write_multi_page_blob(
        &mut self,
        flash: &mut impl Flash,
        ns: u8,
        key: &[u8],
        data: &[u8],
        chunk_start: u8,
    ) -> EspResult {
        // The chunk numbers of one version, and one page that must stay free.
        let max_pages = (self.pages.pages.len() - 1).min(127);
        if data.len() > max_pages * CHUNK_MAX_SIZE {
            return Err(EspErr::NVS_VALUE_TOO_LONG);
        }
        let mut chunks = 0;
        let result = self.write_chunks(flash, ns, key, data, chunk_start, &mut chunks);
        match result {
            // ESP-IDF returns these at once and leaves the chunks. The next init removes them.
            Err(WriteChunks::Abort(e)) => Err(e),
            Err(WriteChunks::Undo(e)) => {
                for chunk in chunk_start..chunk_start.wrapping_add(chunks) {
                    if let Ok(found) = self.find(flash, Query::new(ns, ty::BLOB_DATA, key).chunk(chunk)) {
                        let _ = self.erase_found(flash, &found);
                    }
                }
                Err(e)
            }
            Ok(()) => Ok(()),
        }
    }

    fn write_chunks(
        &mut self,
        flash: &mut impl Flash,
        ns: u8,
        key: &[u8],
        data: &[u8],
        chunk_start: u8,
        chunks: &mut u8,
    ) -> Result<(), WriteChunks> {
        use WriteChunks::*;
        let mut rest = data;
        loop {
            let page = self.pages.current();
            let tailroom = page.tailroom();
            let too_small = tailroom < data.len() || tailroom == 0 && data.is_empty();
            if *chunks == 0 && too_small && tailroom < CHUNK_MAX_SIZE / 10 {
                // Do not start a blob in a nearly full page.
                if page.state() != PageState::Full {
                    page.mark_full(flash).map_err(Abort)?;
                }
                self.pages.request_new_page(flash).map_err(Abort)?;
                if self.pages.current().tailroom() == tailroom {
                    return Err(Abort(EspErr::NVS_NOT_ENOUGH_SPACE));
                }
                continue;
            }
            if tailroom == 0 {
                return Err(Undo(EspErr::NVS_NOT_ENOUGH_SPACE));
            }
            let chunk;
            (chunk, rest) = rest.split_at(rest.len().min(tailroom));
            let result = page.write_item(flash, ns, ty::BLOB_DATA, key, chunk, chunk_start + *chunks);
            *chunks += 1;
            result.map_err(|e| if e == EspErr::NVS_PAGE_FULL { Abort(e) } else { Undo(e) })?;
            if !rest.is_empty() || tailroom - chunk.len() < ENTRY_SIZE {
                if page.state() != PageState::Full {
                    page.mark_full(flash).map_err(Undo)?;
                }
                self.pages.request_new_page(flash).map_err(Undo)?;
            }
            if rest.is_empty() {
                let mut index = [0xff; 8];
                index[..4].copy_from_slice(&(data.len() as u32).to_le_bytes());
                index[4] = *chunks;
                index[5] = chunk_start;
                let result = self.pages.current().write_item(flash, ns, ty::BLOB_IDX, key, &index, CHUNK_ANY);
                return result.map_err(|e| if e == EspErr::NVS_PAGE_FULL { Abort(e) } else { Undo(e) });
            }
        }
    }

    /// Writes a value and removes the old one, whatever its type. Writes nothing if the value is unchanged.
    pub fn write_item(&mut self, flash: &mut impl Flash, ns: u8, datatype: u8, key: &[u8], data: &[u8]) -> EspResult {
        let blob = datatype == ty::BLOB;
        let stored_type = if blob { ty::BLOB_IDX } else { datatype };
        let same_type = self.find(flash, Query::new(ns, stored_type, key)).ok();
        let matched = same_type.is_some();
        let mut old = same_type.or_else(|| self.find(flash, Query::new(ns, ty::ANY, key)).ok());
        let old_seq = old.as_ref().and_then(|f| self.pages.pages[f.page].seq_number());

        if blob {
            let mut start = VER_0;
            if let Some(found) = old.as_ref().filter(|_| matched) {
                if self.cmp_multi_page_blob(flash, ns, key, data).is_ok() {
                    return Ok(());
                }
                start = match found.item.chunk_start() {
                    VER_0 => VER_1,
                    VER_1 => VER_0,
                    _ => return Err(EspErr::FAIL),
                };
            }
            match self.write_multi_page_blob(flash, ns, key, data, start) {
                Err(EspErr::NVS_PAGE_FULL) => return Err(EspErr::NVS_NOT_ENOUGH_SPACE),
                result => result?,
            }
        } else {
            let query = Query::new(ns, datatype, key);
            if let Some(found) = old.as_ref().filter(|_| matched)
                && self.pages.pages[found.page].cmp_item(flash, query, data).is_ok()
            {
                return Ok(());
            }
            let mut result = self.pages.current().write_item(flash, ns, datatype, key, data, CHUNK_ANY);
            if result == Err(EspErr::NVS_PAGE_FULL) {
                if self.pages.current().state() != PageState::Full {
                    self.pages.current().mark_full(flash)?;
                }
                self.pages.request_new_page(flash)?;
                result = self.pages.current().write_item(flash, ns, datatype, key, data, CHUNK_ANY);
                if result == Err(EspErr::NVS_PAGE_FULL) {
                    return Err(EspErr::NVS_NOT_ENOUGH_SPACE);
                }
            }
            result?;
        }

        let Some(found) = &mut old else { return Ok(()) };
        let result = if found.item.datatype() == ty::BLOB_IDX {
            self.erase_multi_page_blob(flash, ns, key, found.item.chunk_start())
        } else {
            let page = &self.pages.pages[found.page];
            let in_use = matches!(page.state(), PageState::Active | PageState::Full);
            if !in_use || page.seq_number() != old_seq {
                // Making room for the new value moved the old one.
                *found = self.find(flash, Query::new(ns, found.item.datatype(), key))?;
            }
            self.erase_found(flash, found)
        };
        match result {
            Err(EspErr::FLASH_OP_FAIL) => Err(EspErr::NVS_REMOVE_FAILED),
            result => result,
        }
    }

    fn blob_index(&mut self, flash: &mut impl Flash, ns: u8, key: &[u8]) -> EspResult<Item> {
        Ok(self.find(flash, Query::new(ns, ty::BLOB_IDX, key))?.item)
    }

    fn read_multi_page_blob(&mut self, flash: &mut impl Flash, ns: u8, key: &[u8], data: &mut [u8]) -> EspResult {
        let blob = self.blob_index(flash, ns, key)?;
        if data.len() != blob.blob_size() as usize {
            return Err(EspErr::FAIL);
        }
        let mut offset = 0;
        for n in 0..blob.chunk_count() {
            let query = Query::new(ns, ty::BLOB_DATA, key).chunk(blob.chunk_start().wrapping_add(n));
            let error = match self.find(flash, query) {
                Err(e) => e,
                Ok(c) if c.item.var_size() > data.len() - offset => EspErr::NVS_INVALID_LENGTH,
                Ok(c) => {
                    let part = &mut data[offset..];
                    self.pages.pages[c.page].read_variable(flash, &c.item, c.index, part)?;
                    offset += c.item.var_size();
                    continue;
                }
            };
            // A broken blob cannot be repaired. ESP-IDF reports it as a plain failure if data is missing.
            let _ = self.erase_multi_page_blob(flash, ns, key, VER_ANY);
            return Err(if offset == data.len() { error } else { EspErr::FAIL });
        }
        if offset == data.len() { Ok(()) } else { Err(EspErr::FAIL) }
    }

    fn cmp_multi_page_blob(&mut self, flash: &mut impl Flash, ns: u8, key: &[u8], data: &[u8]) -> EspResult {
        let differs = Err(EspErr::NVS_CONTENT_DIFFERS);
        let blob = self.blob_index(flash, ns, key)?;
        if data.len() != blob.blob_size() as usize {
            return differs;
        }
        let mut offset = 0;
        for n in 0..blob.chunk_count() {
            let query = Query::new(ns, ty::BLOB_DATA, key).chunk(blob.chunk_start().wrapping_add(n));
            let Ok(chunk) = self.find(flash, query) else { break };
            let size = chunk.item.var_size();
            if size > data.len() - offset {
                return differs;
            }
            // Same quirk as ESP-IDF: it takes the CRC of the start of `data`, not of this chunk, so a blob
            // with more than one chunk always counts as different and is written again.
            if crc32(u32::MAX, &data[..size]) != chunk.item.var_crc() {
                return differs;
            }
            self.pages.pages[chunk.page].cmp_item(flash, query, &data[offset..offset + size])?;
            offset += size;
        }
        if offset == data.len() { Ok(()) } else { Err(EspErr::FAIL) }
    }

    /// Erases the index first. Without it the chunks no longer count.
    fn erase_multi_page_blob(&mut self, flash: &mut impl Flash, ns: u8, key: &[u8], start: u8) -> EspResult {
        let index_query = Query::new(ns, ty::BLOB_IDX, key).start(start);
        let index = self.find(flash, index_query)?;
        // Only the clean-up of a broken blob gets here with VER_ANY, and only that one purges.
        let purge = start == VER_ANY;
        self.pages.pages[index.page].erase_entry_and_span(flash, index.index, purge)?;
        if start != VER_ANY {
            let end = if matches!(start, VER_0 | VER_1) { start.wrapping_add(index.item.chunk_count()) } else { start };
            for chunk in start..end {
                let found = self.find(flash, Query::new(ns, ty::BLOB_DATA, key).chunk(chunk))?;
                self.erase_found(flash, &found)?;
            }
            return Ok(());
        }
        if let Ok(other) = self.find(flash, index_query) {
            self.pages.pages[other.page].erase_entry_and_span(flash, other.index, purge)?;
        }
        for &p in &self.pages.list {
            let page = &mut self.pages.pages[p];
            let (mut at, mut item) = (0, Item::EMPTY);
            while at < ENTRY_COUNT {
                match page.find_item(flash, Query::new(ns, ty::BLOB_DATA, key), &mut at, &mut item) {
                    Err(EspErr::NVS_NOT_FOUND) => break,
                    result => result?,
                }
                page.erase_entry_and_span(flash, at, purge)?;
                at += item.span();
            }
        }
        Ok(())
    }

    /// Reads a value of exactly this type. A string includes its terminating zero.
    pub fn read_item(&mut self, flash: &mut impl Flash, ns: u8, datatype: u8, key: &[u8]) -> EspResult<Vec<u8>> {
        if !is_variable_length(datatype) {
            let mut data = alloc::vec![0; (datatype & 0x0f) as usize];
            let query = Query::new(ns, datatype, key);
            let page = self.find(flash, query)?.page;
            self.pages.pages[page].read_item(flash, query, &mut data)?;
            return Ok(data);
        }
        if datatype == ty::BLOB
            && let Ok(index) = self.blob_index(flash, ns, key)
        {
            let mut data = alloc::vec![0; index.blob_size() as usize];
            match self.read_multi_page_blob(flash, ns, key, &mut data) {
                Err(EspErr::NVS_NOT_FOUND) => {} // Damaged data. Look for the format without an index.
                result => return result.map(|()| data),
            }
        }
        let query = Query::new(ns, datatype, key);
        let found = self.find(flash, query)?;
        let mut data = alloc::vec![0; found.item.var_size()];
        self.pages.pages[found.page].read_item(flash, query, &mut data)?;
        Ok(data)
    }

    pub fn erase_item(&mut self, flash: &mut impl Flash, ns: u8, key: &[u8]) -> EspResult {
        let found = self.find(flash, Query::new(ns, ty::ANY, key))?;
        if found.item.datatype() == ty::BLOB_IDX {
            return self.erase_multi_page_blob(flash, ns, key, found.item.chunk_start());
        }
        self.erase_found(flash, &found)
    }

    pub fn erase_namespace(&mut self, flash: &mut impl Flash, ns: u8) -> EspResult {
        let query = Query { ns, ..Query::all(ty::ANY) };
        for &p in &self.pages.list {
            loop {
                match self.pages.pages[p].erase_item(flash, query, false) {
                    Err(EspErr::NVS_NOT_FOUND) => break,
                    result => result?,
                }
            }
        }
        Ok(())
    }

    /// The stored type of a key.
    pub fn find_key(&mut self, flash: &mut impl Flash, ns: u8, key: &[u8]) -> EspResult<u8> {
        Ok(self.find(flash, Query::new(ns, ty::ANY, key))?.item.datatype())
    }

    /// Calls `f` with namespace name, key and type of every value.
    pub fn entries(&mut self, flash: &mut impl Flash, mut f: impl FnMut(&[u8], &[u8], u8)) {
        let mut items = Vec::new();
        self.for_each(flash, Query::all(ty::ANY), |item| items.push(*item));
        for item in items.iter().filter(|i| i.ns() != NS_INDEX && i.datatype() != ty::BLOB_DATA) {
            if let Some((name, _)) = self.namespaces.iter().find(|(_, index)| *index == item.ns()) {
                f(name.key(), item.key(), item.datatype());
            }
        }
    }

    pub fn stats(&self) -> EspResult<Stats> {
        let mut used = 0;
        for &p in &self.pages.list {
            match self.pages.pages[p].state() {
                PageState::Invalid => return Err(EspErr::INVALID_STATE),
                PageState::Freeing => return Err(EspErr::FAIL),
                PageState::Uninitialized | PageState::Corrupt => {}
                PageState::Active | PageState::Full => used += self.pages.pages[p].used(),
            }
        }
        let total = (self.pages.list.len() + self.pages.free_count()) * ENTRY_COUNT;
        // On a corrupt partition the count of a page can fall below 0. ESP-IDF then gives these numbers too.
        let free = total.wrapping_sub(used);
        Ok(Stats {
            used_entries: used,
            free_entries: free,
            available_entries: free.saturating_sub(ENTRY_COUNT),
            total_entries: total,
            namespace_count: self.namespaces.len(),
        })
    }
}

/// How ESP-IDF leaves the blob write loop on an error.
enum WriteChunks {
    /// Returns the error at once.
    Abort(EspErr),
    /// Erases the chunks written so far.
    Undo(EspErr),
}
