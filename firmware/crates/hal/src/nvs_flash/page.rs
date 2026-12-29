use super::{Flash, item::*};
use crate::{EspErr, EspResult};
use alloc::vec::Vec;

pub const PAGE_SIZE: usize = 4096;
pub const ENTRY_SIZE: usize = 32;
pub const ENTRY_COUNT: usize = 126;
pub const CHUNK_MAX_SIZE: usize = ENTRY_SIZE * (ENTRY_COUNT - 1);
pub const NS_INDEX: u8 = 0;
pub const NS_ANY: u8 = 255;
const NVS_VERSION: u8 = 0xfe; // Counts down.
const INVALID_ENTRY: usize = 0xffff_ffff;
const TABLE_OFFSET: u32 = 32;
const DATA_OFFSET: u32 = 64;

/// Page states only ever clear bits, so a state change needs no erase.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u32)]
pub enum PageState {
    Uninitialized = 0xffff_ffff,
    Active = 0xffff_fffe,
    Full = 0xffff_fffc,
    /// Its entries are being moved to a new page.
    Freeing = 0xffff_fff8,
    /// Unreadable. Erased when the page is needed.
    Corrupt = 0xffff_fff0,
    /// A flash operation failed. The page stays unusable until the next init.
    Invalid = 0,
}
impl PageState {
    fn from_raw(raw: u32) -> Self {
        use PageState::*;
        [Uninitialized, Active, Full, Freeing].into_iter().find(|s| *s as u32 == raw).unwrap_or(Corrupt)
    }
}

const EMPTY: u32 = 3;
const WRITTEN: u32 = 2;
const ERASED: u32 = 0;
const ILLEGAL: u32 = 1;

/// What to look for in [`Page::find_item`].
#[derive(Clone, Copy)]
pub struct Query<'a> {
    pub ns: u8,
    pub datatype: u8,
    pub key: Option<&'a [u8]>,
    pub chunk: u8,
    /// Version of a blob index, or `VER_ANY`.
    pub start: u8,
}
impl<'a> Query<'a> {
    pub fn new(ns: u8, datatype: u8, key: &'a [u8]) -> Self {
        Query { ns, datatype, key: Some(key), chunk: CHUNK_ANY, start: VER_ANY }
    }
    /// Every item of one type in any namespace.
    pub fn all(datatype: u8) -> Self {
        Query { ns: NS_ANY, datatype, key: None, chunk: CHUNK_ANY, start: VER_ANY }
    }
    pub fn chunk(self, chunk: u8) -> Self {
        Query { chunk, ..self }
    }
    pub fn start(self, start: u8) -> Self {
        Query { start, ..self }
    }
}

/// `nvs::Page`. One flash sector: a header, the 2-bit state of each entry, then 126 entries.
pub struct Page {
    base: u32,
    state: PageState,
    seq: u32,
    version: u8,
    table: [u32; 8],
    next_free: usize,
    first_used: usize,
    used: u16,
    erased: u16,
    /// Hash in the high 24 bits, entry index in the low 8, in insertion order. Saves flash reads in searches.
    hashes: Vec<u32>,
}

impl Page {
    pub fn new(sector: u32) -> Self {
        Page {
            base: sector * PAGE_SIZE as u32,
            state: PageState::Invalid,
            seq: u32::MAX,
            version: NVS_VERSION,
            table: [0; 8],
            next_free: INVALID_ENTRY,
            first_used: INVALID_ENTRY,
            used: 0,
            erased: 0,
            hashes: Vec::new(),
        }
    }
    pub fn state(&self) -> PageState {
        self.state
    }
    pub fn used(&self) -> usize {
        self.used as usize
    }

    /// A failed flash operation makes the page unusable.
    fn check<T>(&mut self, result: EspResult<T>) -> EspResult<T> {
        if result.is_err() {
            self.state = PageState::Invalid;
        }
        result
    }

    fn entry_state(&self, index: usize) -> u32 {
        self.table[index / 16] >> (index % 16 * 2) & 3
    }
    fn set_entry_state(&mut self, index: usize, state: u32) {
        let shift = index % 16 * 2;
        let word = &mut self.table[index / 16];
        *word = *word & !(3 << shift) | state << shift;
    }

    pub fn load(&mut self, flash: &mut impl Flash) -> EspResult {
        let mut header = [0u32; 8];
        let result = flash.read(self.base, bytes_mut(&mut header));
        self.check(result)?;
        if header[0] == PageState::Uninitialized as u32 {
            self.state = PageState::Uninitialized;
            // Reading the page is much faster than erasing it.
            let mut block = [0u32; 128];
            for offset in (0..PAGE_SIZE as u32).step_by(512) {
                let result = flash.read(self.base + offset, bytes_mut(&mut block));
                self.check(result)?;
                if block.iter().any(|w| *w != u32::MAX) {
                    self.state = PageState::Corrupt;
                    break;
                }
            }
            return Ok(());
        }
        if header[7] != crc32(u32::MAX, &bytes(&header)[4..28]) {
            self.state = PageState::Corrupt;
            return Ok(());
        }
        self.state = PageState::from_raw(header[0]);
        self.seq = header[1];
        let version = header[2] as u8;
        if version < NVS_VERSION {
            return Err(EspErr::NVS_NEW_VERSION_FOUND);
        }
        self.version = version;
        match self.state {
            PageState::Corrupt => Ok(()),
            _ => self.load_entry_table(flash),
        }
    }

    fn load_entry_table(&mut self, flash: &mut impl Flash) -> EspResult {
        let mut table = [0; 8];
        let result = flash.read(self.base + TABLE_OFFSET, bytes_mut(&mut table));
        self.check(result)?;
        self.table = table;
        self.erased = 0;
        self.used = 0;
        for i in 0..ENTRY_COUNT {
            match self.entry_state(i) {
                WRITTEN => {
                    if self.first_used == INVALID_ENTRY {
                        self.first_used = i;
                    }
                    self.used += 1;
                }
                ERASED => self.erased += 1,
                _ => {}
            }
        }
        if self.state == PageState::Active { self.recover_active(flash) } else { self.recover_full(flash) }
    }

    /// Finds the end of an active page and removes everything that a power loss left half done.
    fn recover_active(&mut self, flash: &mut impl Flash) -> EspResult {
        if let Some(i) = (0..ENTRY_COUNT).find(|i| self.entry_state(*i) == EMPTY) {
            self.next_free = i;
        }
        // Power can fail after an entry was written but before its state was. The first word shows it.
        while self.next_free < ENTRY_COUNT {
            let mut header = [0u32];
            let address = self.entry_address(self.next_free)?;
            let result = flash.read(address, bytes_mut(&mut header));
            self.check(result)?;
            if header[0] == u32::MAX {
                break;
            }
            let old = self.entry_state(self.next_free);
            let result = self.alter_entry_state(flash, self.next_free, ERASED);
            self.check(result)?;
            let result = self.purge(flash, self.next_free, 1);
            self.check(result)?;
            self.next_free += 1;
            if old == WRITTEN {
                self.used -= 1;
            }
            self.erased += 1;
        }

        let mut item = Item::EMPTY;
        let mut last_item = INVALID_ENTRY;
        let end = self.next_free.min(ENTRY_COUNT);
        let mut i = 0;
        while i < end {
            let at = i;
            i += 1;
            match self.entry_state(at) {
                ERASED => {
                    last_item = INVALID_ENTRY;
                    continue;
                }
                ILLEGAL => {
                    last_item = INVALID_ENTRY;
                    let result = self.erase_entry_and_span(flash, at, true);
                    self.check(result)?;
                    continue;
                }
                _ => {}
            }
            last_item = at;
            let result = self.read_entry(flash, at, &mut item);
            self.check(result)?;
            if !item.is_consistent(at) {
                let result = self.erase_entry_and_span(flash, at, true);
                self.check(result)?;
                continue;
            }
            self.hash_insert(&item, at);
            let duplicate = self.hash_find(0, &item);
            if is_variable_length(item.datatype()) {
                i = at + item.span();
                if (at..i).any(|j| self.entry_state(j) != WRITTEN) {
                    last_item = INVALID_ENTRY;
                    let _ = self.erase_entry_and_span(flash, at, true);
                    continue;
                }
            }
            // The type is not part of the hash, so this also replaces an old-format blob by its new index.
            if let Some(duplicate) = duplicate.filter(|d| *d < at) {
                let _ = self.erase_entry_and_span(flash, duplicate, true);
            }
        }

        if last_item != INVALID_ENTRY {
            let (mut found, mut other) = (0, Item::EMPTY);
            // Not as in ESP-IDF, which leaves out the chunk number here. It then takes the data of the old blob for a
            // copy of the new data that was just written, and loses both, if the power failed before the new index was
            // written.
            let query = Query::new(item.ns(), item.datatype(), item.key()).chunk(item.chunk_index());
            if self.find_item(flash, query, &mut found, &mut other).is_ok() && found < last_item {
                let result = self.erase_entry_and_span(flash, found, true);
                self.check(result)?;
            }
        }
        Ok(())
    }

    fn recover_full(&mut self, flash: &mut impl Flash) -> EspResult {
        let mut item = Item::EMPTY;
        let mut i = self.first_used;
        while i < ENTRY_COUNT {
            let at = i;
            i += 1;
            if self.entry_state(at) != WRITTEN {
                continue;
            }
            let result = self.read_entry(flash, at, &mut item);
            self.check(result)?;
            if !item.is_consistent(at) {
                let result = self.erase_entry_and_span(flash, at, true);
                self.check(result)?;
                continue;
            }
            self.hash_insert(&item, at);
            let end = at + item.span();
            if is_variable_length(item.datatype()) && (at + 1..end).any(|j| self.entry_state(j) != WRITTEN) {
                let _ = self.erase_entry_and_span(flash, at, true);
            }
            i = end;
        }
        Ok(())
    }

    fn initialize(&mut self, flash: &mut impl Flash) -> EspResult {
        self.state = PageState::Active;
        let mut header = [u32::MAX; 8];
        header[0] = self.state as u32;
        header[1] = self.seq;
        header[2] = 0xffff_ff00 | self.version as u32;
        header[7] = crc32(u32::MAX, &bytes(&header)[4..28]);
        let result = flash.write(self.base, bytes(&header));
        self.check(result)?;
        self.next_free = 0;
        self.table = [u32::MAX; 8];
        Ok(())
    }

    fn entry_address(&self, index: usize) -> EspResult<u32> {
        if index >= ENTRY_COUNT {
            return Err(EspErr::FAIL);
        }
        Ok(self.base + DATA_OFFSET + (index * ENTRY_SIZE) as u32)
    }
    fn read_entry(&self, flash: &mut impl Flash, index: usize, item: &mut Item) -> EspResult {
        flash.read(self.entry_address(index)?, &mut item.0)
    }

    /// Writes entries, then marks them written. Without the mark they do not count after a power loss.
    fn write_entry(&mut self, flash: &mut impl Flash, item: &Item) -> EspResult {
        let address = self.entry_address(self.next_free)?;
        let result = flash.write(address, &item.0);
        self.check(result)?;
        self.alter_entry_state(flash, self.next_free, WRITTEN)?;
        if self.first_used == INVALID_ENTRY {
            self.first_used = self.next_free;
        }
        self.used += 1;
        self.next_free += 1;
        Ok(())
    }
    fn write_entry_data(&mut self, flash: &mut impl Flash, data: &[u8]) -> EspResult {
        let count = data.len() / ENTRY_SIZE;
        let result = self.entry_address(self.next_free).and_then(|address| flash.write(address, data));
        self.check(result)?;
        self.alter_entry_range_state(flash, self.next_free, self.next_free + count, WRITTEN)?;
        self.used += count as u16;
        self.next_free += count;
        Ok(())
    }

    pub fn write_item(
        &mut self,
        flash: &mut impl Flash,
        ns: u8,
        datatype: u8,
        key: &[u8],
        data: &[u8],
        chunk: u8,
    ) -> EspResult {
        if self.state == PageState::Invalid {
            return Err(EspErr::NVS_INVALID_STATE);
        }
        if self.state == PageState::Uninitialized {
            self.initialize(flash)?;
        }
        if self.state == PageState::Full {
            return Err(EspErr::NVS_PAGE_FULL);
        }
        if c_str(key).len() > 15 {
            return Err(EspErr::NVS_KEY_TOO_LONG);
        }
        if data.len() > CHUNK_MAX_SIZE {
            return Err(EspErr::NVS_VALUE_TOO_LONG);
        }
        let variable = is_variable_length(datatype);
        if !variable && data.len() > 8 {
            return Err(EspErr::INVALID_ARG);
        }
        let span = if variable { 1 + data.len().div_ceil(ENTRY_SIZE) } else { 1 };
        if self.next_free == INVALID_ENTRY || self.next_free + span > ENTRY_COUNT {
            return Err(EspErr::NVS_PAGE_FULL);
        }

        let mut item = Item::new(ns, datatype, span as u8, key, chunk);
        self.hash_insert(&item, self.next_free);
        if !variable {
            item.data_mut()[..data.len()].copy_from_slice(data);
            item.seal();
            return self.write_entry(flash, &item);
        }
        item.data_mut()[..2].copy_from_slice(&(data.len() as u16).to_le_bytes());
        item.data_mut()[4..].copy_from_slice(&crc32(u32::MAX, data).to_le_bytes());
        item.seal();
        self.write_entry(flash, &item)?;
        let (whole, tail) = data.split_at(data.len() - data.len() % ENTRY_SIZE);
        if !whole.is_empty() {
            self.write_entry_data(flash, whole)?;
        }
        if !tail.is_empty() {
            let mut last = Item::EMPTY;
            last.0[..tail.len()].copy_from_slice(tail);
            self.write_entry(flash, &last)?;
        }
        Ok(())
    }

    /// Reads the data after the string or blob header `item` at `index`.
    /// Data with a wrong CRC is erased and reported as not found.
    pub fn read_variable(&mut self, flash: &mut impl Flash, item: &Item, index: usize, data: &mut [u8]) -> EspResult {
        if self.state == PageState::Invalid {
            return Err(EspErr::NVS_INVALID_STATE);
        }
        let data = &mut data[..item.var_size()];
        for (i, part) in data.chunks_mut(ENTRY_SIZE).enumerate() {
            let mut entry = Item::EMPTY;
            self.read_entry(flash, index + 1 + i, &mut entry)?;
            part.copy_from_slice(&entry.0[..part.len()]);
        }
        if crc32(u32::MAX, data) != item.var_crc() {
            self.erase_entry_and_span(flash, index, true)?;
            return Err(EspErr::NVS_NOT_FOUND);
        }
        Ok(())
    }

    pub fn read_item(&mut self, flash: &mut impl Flash, query: Query, data: &mut [u8]) -> EspResult {
        let (mut index, mut item) = (0, Item::EMPTY);
        if self.state == PageState::Invalid {
            return Err(EspErr::NVS_INVALID_STATE);
        }
        self.find_item(flash, query, &mut index, &mut item)?;
        if !is_variable_length(query.datatype) {
            if data.len() != (query.datatype & 0x0f) as usize {
                return Err(EspErr::NVS_TYPE_MISMATCH);
            }
            data.copy_from_slice(&item.data()[..data.len()]);
            return Ok(());
        }
        if data.len() < item.var_size() {
            return Err(EspErr::NVS_INVALID_LENGTH);
        }
        self.read_variable(flash, &item, index, data)
    }

    /// `Ok` if the stored value equals `data`.
    pub fn cmp_item(&mut self, flash: &mut impl Flash, query: Query, data: &[u8]) -> EspResult {
        let (mut index, mut item) = (0, Item::EMPTY);
        if self.state == PageState::Invalid {
            return Err(EspErr::NVS_INVALID_STATE);
        }
        self.find_item(flash, query, &mut index, &mut item)?;
        if !is_variable_length(query.datatype) {
            if data.len() != (query.datatype & 0x0f) as usize {
                return Err(EspErr::NVS_TYPE_MISMATCH);
            }
            return if *data == item.data()[..data.len()] { Ok(()) } else { Err(EspErr::NVS_CONTENT_DIFFERS) };
        }
        if data.len() < item.var_size() {
            return Err(EspErr::NVS_INVALID_LENGTH);
        }
        // An empty blob always counts as different: ESP-IDF compares its CRC with an unset variable.
        let data = &data[..item.var_size()];
        if data.is_empty() || crc32(u32::MAX, data) != item.var_crc() {
            return Err(EspErr::NVS_CONTENT_DIFFERS);
        }
        for (i, part) in data.chunks(ENTRY_SIZE).enumerate() {
            let mut entry = Item::EMPTY;
            self.read_entry(flash, index + 1 + i, &mut entry)?;
            if *part != entry.0[..part.len()] {
                return Err(EspErr::NVS_CONTENT_DIFFERS);
            }
        }
        Ok(())
    }

    pub fn erase_item(&mut self, flash: &mut impl Flash, query: Query, purge: bool) -> EspResult {
        let (mut index, mut item) = (0, Item::EMPTY);
        self.find_item(flash, query, &mut index, &mut item)?;
        self.erase_entry_and_span(flash, index, purge)
    }

    /// Marks an item erased. `purge` also overwrites its content with zeros.
    pub fn erase_entry_and_span(&mut self, flash: &mut impl Flash, index: usize, purge: bool) -> EspResult {
        if index >= ENTRY_COUNT {
            return Err(EspErr::FAIL);
        }
        let mut span = 1;
        if self.entry_state(index) == WRITTEN {
            let mut item = Item::EMPTY;
            self.read_entry(flash, index, &mut item)?;
            self.hash_erase(index);
            if !item.is_consistent(index) {
                self.used = self.used.wrapping_sub(1);
                self.erased = self.erased.wrapping_add(1);
                self.alter_entry_state(flash, index, ERASED)?;
            } else {
                span = item.span();
                for i in index..index + span {
                    if self.entry_state(i) == WRITTEN {
                        self.used = self.used.wrapping_sub(1);
                    }
                    self.erased = self.erased.wrapping_add(1);
                }
                if span == 1 {
                    self.alter_entry_state(flash, index, ERASED)?;
                } else {
                    self.alter_entry_range_state(flash, index, index + span, ERASED)?;
                }
            }
        } else {
            self.alter_entry_state(flash, index, ERASED)?;
        }
        if purge {
            self.purge(flash, index, span)?;
        }

        if index == self.first_used {
            let end = self.next_free.min(ENTRY_COUNT);
            let next = (index + span..end).find(|i| self.entry_state(*i) == WRITTEN);
            self.first_used = next.unwrap_or(INVALID_ENTRY);
        }
        if index + span > self.next_free {
            self.next_free = index + span;
        }
        Ok(())
    }

    fn purge(&mut self, flash: &mut impl Flash, index: usize, count: usize) -> EspResult {
        for i in index..index + count {
            let address = self.entry_address(i)?;
            let result = flash.write(address, &[0; ENTRY_SIZE]);
            self.check(result)?;
        }
        Ok(())
    }

    /// Copies every item to `other`, which must have room.
    pub fn copy_items(&mut self, flash: &mut impl Flash, other: &mut Page) -> EspResult {
        if self.first_used == INVALID_ENTRY {
            return Err(EspErr::NVS_NOT_FOUND);
        }
        if other.state == PageState::Uninitialized {
            other.initialize(flash)?;
        }
        let mut entry = Item::EMPTY;
        let mut index = self.first_used;
        while index < ENTRY_COUNT {
            if self.entry_state(index) != WRITTEN {
                if index == self.first_used {
                    return Err(EspErr::FAIL);
                }
                index += 1;
                continue;
            }
            self.read_entry(flash, index, &mut entry)?;
            other.hash_insert(&entry, other.next_free);
            other.write_entry(flash, &entry)?;
            let end = index + entry.span();
            if end > ENTRY_COUNT {
                return Err(EspErr::FAIL);
            }
            for i in index + 1..end {
                self.read_entry(flash, i, &mut entry)?;
                other.write_entry(flash, &entry)?;
            }
            // ESP-IDF would loop forever on a zero span. Loading has removed such entries already.
            index = end.max(index + 1);
        }
        Ok(())
    }

    fn alter_entry_state(&mut self, flash: &mut impl Flash, index: usize, state: u32) -> EspResult {
        if index >= ENTRY_COUNT {
            return Err(EspErr::FAIL);
        }
        self.set_entry_state(index, state);
        let result = self.write_table_word(flash, index / 16);
        self.check(result)
    }
    /// Changes the last entry first, so that a torn change leaves the first entry in its old state.
    fn alter_entry_range_state(&mut self, flash: &mut impl Flash, begin: usize, end: usize, state: u32) -> EspResult {
        if end > ENTRY_COUNT || end <= begin {
            return Err(EspErr::FAIL);
        }
        for i in (begin..end).rev() {
            self.set_entry_state(i, state);
            if i == begin || (i - 1) / 16 != i / 16 {
                self.write_table_word(flash, i / 16)?;
            }
        }
        Ok(())
    }
    fn write_table_word(&mut self, flash: &mut impl Flash, word: usize) -> EspResult {
        flash.write(self.base + TABLE_OFFSET + word as u32 * 4, &self.table[word].to_le_bytes())
    }
    fn alter_page_state(&mut self, flash: &mut impl Flash, state: PageState) -> EspResult {
        let result = flash.write(self.base, &(state as u32).to_le_bytes());
        self.check(result)?;
        self.state = state;
        Ok(())
    }

    /// Finds the next match at or after `index`. `index` and `item` are only meaningful on `Ok`, except that
    /// `item` keeps the last entry read, which [`super::storage`] relies on as ESP-IDF does.
    pub fn find_item(&mut self, flash: &mut impl Flash, query: Query, index: &mut usize, item: &mut Item) -> EspResult {
        let not_found = Err(EspErr::NVS_NOT_FOUND);
        if matches!(self.state, PageState::Corrupt | PageState::Invalid | PageState::Uninitialized) {
            return not_found;
        }
        if *index >= ENTRY_COUNT {
            return not_found;
        }
        let Query { ns, datatype, key, chunk, start } = query;
        let any_chunk = chunk == CHUNK_ANY;
        // If the page has no entry, this is INVALID_ENTRY and the search ends at once.
        let mut i = if *index > self.first_used { *index } else { self.first_used };
        let end = self.next_free.min(ENTRY_COUNT);
        // The hash covers the chunk number, so it cannot find "any data chunk".
        if let Some(key) = key.filter(|_| ns != NS_ANY && !(datatype == ty::BLOB_DATA && any_chunk)) {
            match self.hash_find(i, &Item::new(ns, datatype, 0, key, chunk)) {
                Some(found) if found < ENTRY_COUNT => i = found,
                _ => return not_found,
            }
        }
        while i < end {
            let at = i;
            i += 1;
            if self.entry_state(at) != WRITTEN {
                continue;
            }
            let result = self.read_entry(flash, at, item);
            self.check(result)?;
            if !item.is_consistent(at) {
                let result = self.erase_entry_and_span(flash, at, true);
                self.check(result)?;
                continue;
            }
            let found = item.datatype();
            if is_variable_length(found) {
                i = at + item.span();
            }
            if ns != NS_ANY && item.ns() != ns || key.is_some_and(|k| !same_name(k, item.key())) {
                continue;
            }
            let other_chunk = if any_chunk { found != ty::BLOB_DATA } else { item.chunk_index() != chunk };
            if datatype == ty::BLOB_DATA && other_chunk {
                continue;
            }
            if any_chunk && datatype == ty::BLOB {
                if found == ty::BLOB_IDX {
                    return Err(EspErr::NVS_TYPE_MISMATCH);
                }
                if found == ty::BLOB_DATA {
                    continue;
                }
            }
            if datatype == ty::BLOB_IDX
                && (item.chunk_index() != CHUNK_ANY || start != VER_ANY && item.chunk_start() != start)
            {
                continue;
            }
            if datatype != ty::ANY && found != datatype {
                if key.is_none() && ns == NS_ANY && any_chunk {
                    continue;
                }
                *index = at;
                return Err(EspErr::NVS_TYPE_MISMATCH);
            }
            *index = at;
            return Ok(());
        }
        not_found
    }

    pub fn seq_number(&self) -> Option<u32> {
        match self.state {
            PageState::Uninitialized | PageState::Invalid | PageState::Corrupt => None,
            _ => Some(self.seq),
        }
    }
    pub fn set_seq_number(&mut self, seq: u32) {
        if self.state == PageState::Uninitialized {
            self.seq = seq;
        }
    }

    pub fn erase(&mut self, flash: &mut impl Flash) -> EspResult {
        let result = flash.erase(self.base, PAGE_SIZE as u32);
        self.check(result)?;
        self.used = 0;
        self.erased = 0;
        self.first_used = INVALID_ENTRY;
        self.next_free = INVALID_ENTRY;
        self.state = PageState::Uninitialized;
        self.hashes = Vec::new();
        Ok(())
    }
    pub fn mark_freeing(&mut self, flash: &mut impl Flash) -> EspResult {
        if !matches!(self.state, PageState::Full | PageState::Active) {
            return Err(EspErr::NVS_INVALID_STATE);
        }
        self.alter_page_state(flash, PageState::Freeing)
    }
    pub fn mark_full(&mut self, flash: &mut impl Flash) -> EspResult {
        if self.state != PageState::Active {
            return Err(EspErr::NVS_INVALID_STATE);
        }
        self.alter_page_state(flash, PageState::Full)
    }

    /// Data bytes that still fit after one more header.
    pub fn tailroom(&self) -> usize {
        match self.state {
            PageState::Uninitialized => CHUNK_MAX_SIZE,
            PageState::Full => 0,
            _ if self.next_free < ENTRY_COUNT - 1 => (ENTRY_COUNT - self.next_free - 1) * ENTRY_SIZE,
            _ => 0,
        }
    }

    fn hash_insert(&mut self, item: &Item, index: usize) {
        self.hashes.push(item.hash() << 8 | index as u32 & 0xff);
    }
    fn hash_erase(&mut self, index: usize) {
        if let Some(at) = self.hashes.iter().position(|h| *h as u8 as usize == index) {
            self.hashes.remove(at);
        }
    }
    /// The first inserted, not the lowest, matching entry at or after `start`.
    fn hash_find(&self, start: usize, item: &Item) -> Option<usize> {
        let hash = item.hash();
        self.hashes.iter().find(|h| **h >> 8 == hash && **h as u8 as usize >= start).map(|h| *h as u8 as usize)
    }
}

/// Words as flash bytes. Both the ESP32-S3 and the test hosts are little endian.
fn bytes(words: &[u32]) -> &[u8] {
    // SAFETY: any u32 slice is a valid byte slice of four times the length.
    unsafe { core::slice::from_raw_parts(words.as_ptr().cast(), size_of_val(words)) }
}
fn bytes_mut(words: &mut [u32]) -> &mut [u8] {
    // SAFETY: as above, and every bit pattern is a valid u32.
    unsafe { core::slice::from_raw_parts_mut(words.as_mut_ptr().cast(), size_of_val(words)) }
}
