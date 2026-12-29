//! Who still owes the task watchdog a sign of life. `esp_task_wdt` keeps the same list: the hardware
//! timer restarts when every entry has reported once.
use core::ffi::CStr;

const ENTRIES: usize = 32;

#[derive(Clone, Copy)]
pub struct Entry {
    pub name: &'static CStr,
    pub core: u8,
    fed: bool,
}
pub struct WatchdogTable([Option<Entry>; ENTRIES]);
impl WatchdogTable {
    #[allow(clippy::new_without_default)]
    pub const fn new() -> Self {
        WatchdogTable([None; ENTRIES])
    }
    /// `None` when the table is full.
    pub fn add(&mut self, name: &'static CStr, core: u8) -> Option<u8> {
        let index = self.0.iter().position(Option::is_none)?;
        self.0[index] = Some(Entry { name, core, fed: false });
        Some(index as u8)
    }
    /// True when the hardware timer must restart, because no other entry is missing.
    pub fn remove(&mut self, index: u8) -> bool {
        self.0[index as usize] = None;
        self.round_done()
    }
    /// True when this was the last missing entry and the hardware timer must restart.
    pub fn feed(&mut self, index: u8) -> bool {
        if let Some(entry) = &mut self.0[index as usize] {
            entry.fed = true;
        }
        self.round_done()
    }
    fn round_done(&mut self) -> bool {
        if self.late().next().is_some() {
            return false;
        }
        self.0.iter_mut().flatten().for_each(|e| e.fed = false);
        true
    }
    /// The entries that have not reported since the last restart.
    pub fn late(&self) -> impl Iterator<Item = &Entry> {
        self.0.iter().flatten().filter(|e| !e.fed)
    }
}
