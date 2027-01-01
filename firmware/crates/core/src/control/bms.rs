//! Reads the values of the BMS of the board: what to ask, and what is known.
use crate::{
    control::reads::Reads,
    protocol::{BMS_CELLS_PER_PACKET, BMS_MAX_CELLS, BMS_SUMMARY, BoardBms, bms::FRESH},
};

/// Between the summary and the parts of the cells, which follow one after the other.
const PART_INTERVAL_MS: i64 = 100;
const OLD_MS: i64 = 3000;
/// A cell that the board has not sent yet.
pub const BMS_CELL_UNKNOWN: u16 = 0x7FFF;

/// What the page shows.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct BmsView {
    /// Without cells: the board has no BMS.
    pub summary: BoardBms,
    /// As in the packet: mV, and the highest bit for a cell that is balancing.
    pub cells: [u16; BMS_MAX_CELLS],
    pub old: bool,
}
pub struct Bms {
    reads: Reads,
    /// Since the last answer or, if that is later, since the first request of this page.
    silent_since: i64,
    summary: Option<BoardBms>,
    /// The last answer had fresh values.
    available: bool,
    cells: [u16; BMS_MAX_CELLS],
    /// The open page shows the cells.
    with_cells: bool,
    /// Parts of the cells that were asked for since the last summary.
    parts: usize,
}
impl Bms {
    pub const fn new() -> Self {
        Bms {
            reads: Reads::new(),
            silent_since: 0,
            summary: None,
            available: false,
            cells: [BMS_CELL_UNKNOWN; BMS_MAX_CELLS],
            with_cells: false,
            parts: 0,
        }
    }
    pub fn link_lost(&mut self) {
        self.reads.restart();
        (self.summary, self.available) = (None, false);
    }
    /// For another page. 0 stops reading.
    pub fn set_reads(&mut self, ms: i64, with_cells: bool) {
        self.reads.set_interval(ms);
        self.with_cells = with_cells;
    }
    /// The request that is due now: [`BMS_SUMMARY`], or the first cell of a part.
    pub fn next(&mut self, now: i64) -> Option<u8> {
        if self.reads.last.is_none() {
            self.silent_since = now;
        }
        if self.reads.due(now, self.summary.is_some()) {
            self.parts = 0;
            return Some(BMS_SUMMARY);
        }
        let from = self.parts * BMS_CELLS_PER_PACKET;
        let cells = self.summary.map_or(0, |s| s.cells.into());
        if !self.with_cells || from >= cells || now - self.reads.last? < PART_INTERVAL_MS * (self.parts as i64 + 1) {
            return None;
        }
        self.parts += 1;
        Some(from as u8)
    }
    pub fn summary_received(&mut self, now: i64, summary: BoardBms) {
        // Without a request, it is from before the link was lost.
        if self.reads.last.is_none() {
            return;
        }
        self.silent_since = now;
        self.available = summary.cells > 0 && summary.flags & FRESH != 0;
        let known = self.summary.map_or(0, |s| s.cells);
        // The old values of a BMS that is gone stay.
        if summary.cells == 0 && known > 0 {
            return;
        }
        if summary.cells != known {
            self.cells = [BMS_CELL_UNKNOWN; BMS_MAX_CELLS];
        }
        self.summary = Some(summary);
    }
    pub fn cells_received(&mut self, from: usize, cells: &[[u8; 2]]) {
        for (known, new) in self.cells[from..].iter_mut().zip(cells) {
            *known = u16::from_be_bytes(*new);
        }
    }
    /// The board has a BMS with fresh values.
    pub fn available(&self) -> bool {
        self.available
    }
    /// `None` until the first answer.
    pub fn view(&self, now: i64) -> Option<BmsView> {
        let silent = self.reads.last.is_some() && now - self.silent_since > OLD_MS;
        Some(BmsView { summary: self.summary?, cells: self.cells, old: silent || !self.available })
    }
}
impl Default for Bms {
    fn default() -> Self {
        Self::new()
    }
}
