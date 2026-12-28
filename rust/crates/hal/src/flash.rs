//! SPI flash, the partition table and the OTA boot selection, as in ESP-IDF.
//!
//! # Rules for callers on the device
//!
//! Nothing can use flash or PSRAM during an operation, so the other core stops and all interrupts are off:
//! about 0.1 ms for a read or write of up to 512 bytes, 45 to 400 ms to erase one sector (4 KB). Therefore:
//!
//! - The stack of the calling task must be in internal RAM. The operation panics otherwise, as ESP-IDF does.
//!   It needs about 1 KB of stack.
//! - Buffers can be anywhere. Data goes through a buffer in internal RAM.
//! - Do not call this with a [`Critical`](crate::sync::Critical) held, from an interrupt, or while something
//!   else has to happen within an erase time.
use crate::{EspErr, EspResult, backend::flash_io, nvs_flash::Flash, sync::Mutex};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// Erase unit.
pub const SECTOR_SIZE: u32 = 4096;
const TABLE_OFFSET: u32 = 0x8000;
const TABLE_SIZE: usize = 0xC00;
const ENTRY_SIZE: usize = 32;
const ENTRY_MAGIC: [u8; 2] = [0xAA, 0x50];

/// Partition types and subtypes of ESP-IDF.
pub const TYPE_APP: u8 = 0x00;
pub const TYPE_DATA: u8 = 0x01;
pub const APP_FACTORY: u8 = 0x00;
pub const APP_OTA_0: u8 = 0x10;
pub const APP_OTA_MAX: u8 = 0x20;
pub const APP_TEST: u8 = 0x20;
pub const DATA_OTA: u8 = 0x00;
pub const DATA_NVS: u8 = 0x02;
pub const DATA_COREDUMP: u8 = 0x03;
pub const DATA_LITTLEFS: u8 = 0x83;

/// Reads at any address and length.
pub fn read(address: u32, data: &mut [u8]) -> EspResult {
    check(address, data.len())?;
    flash_io::read(address, data)
}
/// Writes at any address and length. Can only clear bits: erase first.
pub fn write(address: u32, data: &[u8]) -> EspResult {
    check(address, data.len())?;
    flash_io::write(address, data)
}
/// Sets whole sectors to 0xff. Other tasks and interrupts run between two sectors.
pub fn erase(address: u32, size: u32) -> EspResult {
    check(address, size as usize)?;
    if !address.is_multiple_of(SECTOR_SIZE) {
        return Err(EspErr::INVALID_ARG);
    }
    if !size.is_multiple_of(SECTOR_SIZE) {
        return Err(EspErr::INVALID_SIZE);
    }
    (address..address + size).step_by(SECTOR_SIZE as usize).try_for_each(flash_io::erase_sector)
}
/// Size of the flash chip in bytes.
pub fn size() -> u32 {
    flash_io::size()
}
fn check(address: u32, len: usize) -> EspResult {
    let end = u32::try_from(len).ok().and_then(|len| address.checked_add(len));
    if end.is_none_or(|end| end > size()) { Err(EspErr::INVALID_ARG) } else { Ok(()) }
}

/// One entry of the partition table. Its functions use offsets from the start of the partition.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Partition {
    pub kind: u8,
    pub subtype: u8,
    pub address: u32,
    pub size: u32,
    label: [u8; 16],
    readonly: bool,
}
impl Partition {
    pub fn label(&self) -> &str {
        let len = self.label.iter().position(|b| *b == 0).unwrap_or(self.label.len());
        core::str::from_utf8(&self.label[..len]).unwrap_or("")
    }
    pub fn is_ota_app(&self) -> bool {
        self.kind == TYPE_APP && (APP_OTA_0..APP_OTA_MAX).contains(&self.subtype)
    }
    /// The checks of `esp_partition_*`.
    fn range(&self, offset: u32, len: usize) -> EspResult<u32> {
        if offset > self.size {
            return Err(EspErr::INVALID_ARG);
        }
        if len > (self.size - offset) as usize {
            return Err(EspErr::INVALID_SIZE);
        }
        Ok(self.address + offset)
    }
    fn writable(&self) -> EspResult {
        if self.readonly { Err(EspErr::NOT_ALLOWED) } else { Ok(()) }
    }
    pub fn read(&self, offset: u32, data: &mut [u8]) -> EspResult {
        read(self.range(offset, data.len())?, data)
    }
    pub fn write(&self, offset: u32, data: &[u8]) -> EspResult {
        self.writable()?;
        write(self.range(offset, data.len())?, data)
    }
    pub fn erase(&self, offset: u32, size: u32) -> EspResult {
        self.writable()?;
        erase(self.range(offset, size as usize)?, size)
    }
}
impl Flash for Partition {
    fn size(&self) -> u32 {
        self.size
    }
    fn read(&mut self, offset: u32, data: &mut [u8]) -> EspResult {
        Partition::read(self, offset, data)
    }
    fn write(&mut self, offset: u32, data: &[u8]) -> EspResult {
        Partition::write(self, offset, data)
    }
    fn erase(&mut self, offset: u32, size: u32) -> EspResult {
        Partition::erase(self, offset, size)
    }
}

static TABLE: Mutex<Option<Vec<Partition>>> = Mutex::new(None);
/// Counts how often a host test got a new flash chip. Always 0 on the device.
static CHIP: AtomicU32 = AtomicU32::new(0);
#[doc(hidden)]
pub fn chip_generation() -> u32 {
    CHIP.load(Relaxed)
}
/// Host tests change the flash behind the cache.
#[cfg(not(target_os = "none"))]
pub(crate) fn forget_table() {
    *TABLE.lock() = None;
    CHIP.fetch_add(1, Relaxed);
}

/// All partitions in the order of the table. The table is read once.
pub fn partitions() -> EspResult<Vec<Partition>> {
    let mut table = TABLE.lock();
    if let Some(table) = &*table {
        return Ok(table.clone());
    }
    let mut raw = alloc::vec![0; TABLE_SIZE];
    read(TABLE_OFFSET, &mut raw)?;
    let word = |e: &[u8], at: usize| u32::from_le_bytes([e[at], e[at + 1], e[at + 2], e[at + 3]]);
    let entries = raw.chunks_exact(ENTRY_SIZE).take_while(|e| e[..2] == ENTRY_MAGIC);
    let found: Vec<_> = entries
        .map(|e| Partition {
            kind: e[2],
            subtype: e[3],
            address: word(e, 4),
            size: word(e, 8),
            label: core::array::from_fn(|i| e[12 + i]),
            readonly: word(e, 28) & 2 != 0,
        })
        .collect();
    // The bootloader has already checked the MD5 of the table.
    if found.is_empty() {
        return Err(EspErr::NOT_FOUND);
    }
    Ok(table.insert(found).clone())
}
/// `esp_partition_find_first`: `None` matches everything.
pub fn find(kind: u8, subtype: Option<u8>, label: Option<&str>) -> Option<Partition> {
    let matches = |p: &Partition| {
        p.kind == kind && subtype.is_none_or(|s| s == p.subtype) && label.is_none_or(|l| l == p.label())
    };
    partitions().ok()?.into_iter().find(matches)
}

/// One of the two copies of `esp_ota_select_entry_t` in the `otadata` partition.
#[derive(Clone, Copy)]
struct OtaSelect([u8; ENTRY_SIZE]);
impl OtaSelect {
    /// `ESP_OTA_IMG_UNDEFINED`: boots without a trial run, because app rollback is off in the bootloader.
    const STATE_UNDEFINED: u32 = u32::MAX;

    fn word(&self, at: usize) -> u32 {
        u32::from_le_bytes([self.0[at], self.0[at + 1], self.0[at + 2], self.0[at + 3]])
    }
    fn seq(&self) -> u32 {
        self.word(0)
    }
    /// Marked as unusable: never written, invalid or aborted.
    fn is_invalid(&self) -> bool {
        self.seq() == u32::MAX || matches!(self.word(24), 3 | 4)
    }
    fn is_valid(&self) -> bool {
        !self.is_invalid() && self.word(28) == Self::crc(self.seq())
    }
    /// `esp_rom_crc32_le(UINT32_MAX, seq, 4)`.
    fn crc(seq: u32) -> u32 {
        !seq.to_le_bytes().iter().fold(0, |crc, byte| {
            (0..8).fold(crc ^ *byte as u32, |c, _| (c >> 1) ^ if c & 1 != 0 { 0xEDB8_8320 } else { 0 })
        })
    }
    fn update(&mut self, seq: u32) {
        self.0[0..4].copy_from_slice(&seq.to_le_bytes());
        self.0[24..28].copy_from_slice(&Self::STATE_UNDEFINED.to_le_bytes());
        self.0[28..32].copy_from_slice(&Self::crc(seq).to_le_bytes());
    }
}
struct OtaData {
    partition: Partition,
    copies: [OtaSelect; 2],
}
impl OtaData {
    fn read() -> EspResult<Self> {
        let partition = find(TYPE_DATA, Some(DATA_OTA), None).ok_or(EspErr::NOT_FOUND)?;
        let mut copies = [OtaSelect([0; ENTRY_SIZE]); 2];
        partition.read(0, &mut copies[0].0)?;
        partition.read(SECTOR_SIZE, &mut copies[1].0)?;
        Ok(OtaData { partition, copies })
    }
    /// The copy that the bootloader uses.
    fn active(&self) -> Option<usize> {
        let [a, b] = &self.copies;
        match (a.is_valid(), b.is_valid()) {
            (true, true) => Some((b.seq() > a.seq()) as usize),
            (true, false) => Some(0),
            (false, true) => Some(1),
            (false, false) => None,
        }
    }
}
fn ota_app(slot: u32) -> Option<Partition> {
    find(TYPE_APP, Some(APP_OTA_0 + slot as u8), None)
}
fn ota_app_count() -> u32 {
    (0..(APP_OTA_MAX - APP_OTA_0) as u32).take_while(|slot| ota_app(*slot).is_some()).count() as u32
}
fn default_boot_partition() -> Option<Partition> {
    let ota = (APP_OTA_0..APP_OTA_MAX).map(Some);
    [Some(APP_FACTORY)].into_iter().chain(ota).chain([Some(APP_TEST)]).find_map(|s| find(TYPE_APP, s, None))
}

/// `esp_ota_get_boot_partition`: the app that the next restart starts.
pub fn boot_partition() -> Option<Partition> {
    let data = OtaData::read().ok()?;
    let count = ota_app_count();
    match data.active() {
        Some(active) if count > 0 => ota_app(data.copies[active].seq().wrapping_sub(1) % count),
        _ => default_boot_partition(),
    }
}
/// `esp_ota_get_running_partition`.
pub fn running_partition() -> Option<Partition> {
    let Some(address) = flash_io::running_address() else { return boot_partition() };
    let contains = |p: &Partition| p.kind == TYPE_APP && (p.address..p.address + p.size).contains(&address);
    partitions().ok()?.into_iter().find(contains)
}
/// `esp_ota_get_next_update_partition(NULL)`: the OTA slot after the running one, or the first one.
pub fn next_update_partition() -> Option<Partition> {
    let running = running_partition()?;
    let mut slots: Vec<_> = partitions().ok()?.into_iter().filter(Partition::is_ota_app).collect();
    slots.sort_by_key(|p| p.subtype);
    let next = slots.iter().position(|p| *p == running).map_or(0, |i| i + 1);
    slots.get(next).or(slots.first()).copied()
}
/// `esp_ota_set_boot_partition_skip_validate`: the next restart starts this app. The caller must have checked
/// the image, or the remote may not start again. Power loss in between keeps the old selection.
pub fn set_boot_partition(partition: &Partition) -> EspResult {
    if partition.kind != TYPE_APP {
        return Err(EspErr::INVALID_ARG);
    }
    if partition.subtype == APP_FACTORY {
        let data = find(TYPE_DATA, Some(DATA_OTA), None).ok_or(EspErr::NOT_FOUND)?;
        return data.erase(0, data.size);
    }
    let mut data = OtaData::read()?;
    let count = ota_app_count();
    let slot = (partition.subtype & 0x0f) as u32;
    if slot >= count {
        return Err(EspErr::INVALID_ARG);
    }
    // The bootloader starts slot (seq - 1) % count of the valid copy with the highest seq.
    let (copy, seq) = match data.active() {
        Some(active) => {
            let current = data.copies[active].seq();
            if current.wrapping_sub(1) % count == slot {
                (active, current)
            } else {
                let base = (slot + 1) % count;
                let rounds = current.saturating_sub(base).div_ceil(count);
                (1 - active, base + rounds * count)
            }
        }
        None => (0, slot + 1),
    };
    data.copies[copy].update(seq);
    let offset = copy as u32 * SECTOR_SIZE;
    data.partition.erase(offset, SECTOR_SIZE)?;
    data.partition.write(offset, &data.copies[copy].0)
}
