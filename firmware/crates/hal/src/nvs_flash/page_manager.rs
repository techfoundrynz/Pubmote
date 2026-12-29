use super::{Flash, item::*, page::*};
use crate::{EspErr, EspResult};
use alloc::{collections::VecDeque, vec::Vec};

/// `nvs::PageManager`. Keeps the pages in write order and always one page free, so that garbage can be collected.
#[derive(Default)]
pub struct PageManager {
    pub pages: Vec<Page>,
    /// Indices into `pages`, oldest first. New items go to the last one.
    pub list: Vec<usize>,
    free: VecDeque<usize>,
    seq: u32,
}

impl PageManager {
    pub fn load(flash: &mut impl Flash, sectors: u32) -> EspResult<Self> {
        let mut m = PageManager { pages: (0..sectors).map(Page::new).collect(), ..Default::default() };
        for i in 0..m.pages.len() {
            m.pages[i].load(flash)?;
            match m.pages[i].seq_number() {
                None => m.free.push_back(i),
                Some(seq) => {
                    let later = |p: &usize| m.pages[*p].seq_number().is_some_and(|other| other > seq);
                    let at = m.list.iter().position(later).unwrap_or(m.list.len());
                    m.list.insert(at, i);
                }
            }
        }
        let Some(&last) = m.list.last() else {
            m.activate_page(flash)?;
            return Ok(m);
        };
        m.seq = m.pages[last].seq_number().unwrap().wrapping_add(1);
        m.remove_duplicate_of_last_item(flash, last);
        m.finish_freeing(flash)?;
        if m.free.is_empty() {
            return Err(EspErr::NVS_NO_FREE_PAGES);
        }
        Ok(m)
    }

    pub fn current(&mut self) -> &mut Page {
        let last = *self.list.last().unwrap();
        &mut self.pages[last]
    }

    /// Power can fail after a new value was written but before the old one was erased.
    fn remove_duplicate_of_last_item(&mut self, flash: &mut impl Flash, last: usize) {
        let mut item = Item::EMPTY;
        let (mut index, mut found) = (0, false);
        while self.pages[last].find_item(flash, Query::all(ty::ANY), &mut index, &mut item).is_ok() {
            index += item.span();
            found = true;
        }
        if !found {
            return;
        }
        let earlier = &self.list[..self.list.len() - 1];
        let mut erase = |datatype| {
            let query = Query::new(item.ns(), datatype, item.key()).chunk(item.chunk_index());
            earlier.iter().any(|&p| {
                let page = &mut self.pages[p];
                page.state() != PageState::Freeing && page.erase_item(flash, query, true).is_ok()
            })
        };
        if !erase(item.datatype()) && item.datatype() == ty::BLOB_IDX {
            erase(ty::BLOB); // The old value was in the format before blob indexes.
        }
    }

    /// Repeats a page move that a power loss interrupted.
    fn finish_freeing(&mut self, flash: &mut impl Flash) -> EspResult {
        let Some(at) = self.list.iter().position(|p| self.pages[*p].state() == PageState::Freeing) else {
            return Ok(());
        };
        let freeing = self.list[at];
        let newest = *self.list.last().unwrap();
        if self.pages[newest].state() == PageState::Active {
            self.pages[newest].erase(flash)?;
            self.list.pop();
            self.free.push_back(newest);
        }
        self.activate_page(flash)?;
        self.move_items(flash, freeing)?;
        self.list.retain(|p| *p != freeing);
        self.free.push_back(freeing);
        Ok(())
    }

    /// Copies all items of page `from` to the current page, then erases `from`.
    fn move_items(&mut self, flash: &mut impl Flash, from: usize) -> EspResult {
        let to = *self.list.last().unwrap();
        let [from, to] = self.pages.get_disjoint_mut([from, to]).map_err(|_| EspErr::FAIL)?;
        match from.copy_items(flash, to) {
            Ok(()) | Err(EspErr::NVS_NOT_FOUND) => from.erase(flash),
            error => error,
        }
    }

    pub fn request_new_page(&mut self, flash: &mut impl Flash) -> EspResult {
        if self.free.is_empty() {
            return Err(EspErr::NVS_INVALID_STATE);
        }
        if self.free.len() >= 2 {
            return self.activate_page(flash);
        }
        // Move the page that gives back the most space, the oldest of equals.
        let (mut best, mut unused) = (0, 0);
        for &p in &self.list {
            let n = ENTRY_COUNT - self.pages[p].used();
            if n > unused {
                (best, unused) = (p, n);
            }
        }
        if unused == 0 {
            return Err(EspErr::NVS_NOT_ENOUGH_SPACE);
        }
        let used = self.pages[best].used();
        self.pages[best].mark_freeing(flash)?;
        self.activate_page(flash)?;
        self.move_items(flash, best)?;
        if self.current().used() != used {
            return Err(EspErr::FAIL);
        }
        self.list.retain(|p| *p != best);
        self.free.push_back(best);
        Ok(())
    }

    fn activate_page(&mut self, flash: &mut impl Flash) -> EspResult {
        let page = *self.free.front().ok_or(EspErr::NVS_NOT_ENOUGH_SPACE)?;
        if self.pages[page].state() == PageState::Corrupt {
            self.pages[page].erase(flash)?;
        }
        self.free.pop_front();
        self.list.push(page);
        self.pages[page].set_seq_number(self.seq);
        self.seq = self.seq.wrapping_add(1);
        Ok(())
    }

    pub fn free_count(&self) -> usize {
        self.free.len()
    }
}
