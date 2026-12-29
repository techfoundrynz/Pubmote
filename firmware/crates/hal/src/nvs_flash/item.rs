use super::{ENTRY_COUNT, ENTRY_SIZE};

pub const CHUNK_ANY: u8 = 0xff;
/// Chunk numbers of a blob start here. An update writes the other version, then removes the old one.
pub const VER_0: u8 = 0;
pub const VER_1: u8 = 0x80;
pub const VER_ANY: u8 = 0xff;

/// `nvs::ItemType`. The low digit is the size of the number types.
pub mod ty {
    pub const U8: u8 = 0x01;
    pub const I8: u8 = 0x11;
    pub const U16: u8 = 0x02;
    pub const I16: u8 = 0x12;
    pub const U32: u8 = 0x04;
    pub const I32: u8 = 0x14;
    pub const U64: u8 = 0x08;
    pub const I64: u8 = 0x18;
    pub const FLOAT: u8 = 0x24;
    pub const DOUBLE: u8 = 0x28;
    pub const SZ: u8 = 0x21;
    /// Blob in one entry group, written by ESP-IDF before 3.2.
    pub const BLOB: u8 = 0x41;
    pub const BLOB_DATA: u8 = 0x42;
    pub const BLOB_IDX: u8 = 0x48;
    pub const ANY: u8 = 0xff;
}

pub fn is_variable_length(datatype: u8) -> bool {
    matches!(datatype, ty::BLOB | ty::SZ | ty::BLOB_DATA)
}

/// The CRC32 of the ROM (`esp_rom_crc32_le`), which continues from `crc`.
pub fn crc32(crc: u32, data: &[u8]) -> u32 {
    // Half-byte table: fast enough for these sizes, and only 64 bytes.
    const TABLE: [u32; 16] = {
        let mut table = [0; 16];
        let mut i = 0;
        while i < 16 {
            let mut c = i as u32;
            let mut bit = 0;
            while bit < 4 {
                c = if c & 1 != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 };
                bit += 1;
            }
            table[i] = c;
            i += 1;
        }
        table
    };
    let mut c = !crc;
    for &b in data {
        c ^= b as u32;
        c = TABLE[(c & 15) as usize] ^ (c >> 4);
        c = TABLE[(c & 15) as usize] ^ (c >> 4);
    }
    !c
}

/// The part of a key or name before a terminating zero.
pub fn c_str(bytes: &[u8]) -> &[u8] {
    &bytes[..bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len())]
}
/// `strncmp(a, b, 15) == 0`: names are compared up to the longest valid length only.
pub fn same_name(a: &[u8], b: &[u8]) -> bool {
    fn cut(name: &[u8]) -> &[u8] {
        let name = c_str(name);
        &name[..name.len().min(15)]
    }
    cut(a) == cut(b)
}

/// One 32-byte flash entry, in flash layout.
#[derive(Clone, Copy)]
#[repr(C, align(4))]
pub struct Item(pub [u8; ENTRY_SIZE]);

impl Item {
    pub const EMPTY: Item = Item([0xff; ENTRY_SIZE]);

    pub fn new(ns: u8, datatype: u8, span: u8, key: &[u8], chunk: u8) -> Self {
        let mut item = Self::EMPTY;
        item.0[..4].copy_from_slice(&[ns, datatype, span, chunk]);
        item.0[8..24].fill(0);
        let key = &c_str(key)[..c_str(key).len().min(15)];
        item.0[8..8 + key.len()].copy_from_slice(key);
        item
    }
    fn word(&self, at: usize) -> u32 {
        u32::from_le_bytes([self.0[at], self.0[at + 1], self.0[at + 2], self.0[at + 3]])
    }
    pub fn ns(&self) -> u8 {
        self.0[0]
    }
    pub fn datatype(&self) -> u8 {
        self.0[1]
    }
    pub fn span(&self) -> usize {
        self.0[2] as usize
    }
    pub fn chunk_index(&self) -> u8 {
        self.0[3]
    }
    pub fn crc(&self) -> u32 {
        self.word(4)
    }
    pub fn key(&self) -> &[u8] {
        c_str(&self.0[8..24])
    }
    /// The value of a number type.
    pub fn data(&self) -> &[u8] {
        &self.0[24..]
    }
    pub fn data_mut(&mut self) -> &mut [u8] {
        &mut self.0[24..]
    }
    /// Data bytes that follow a string or blob header.
    pub fn var_size(&self) -> usize {
        u16::from_le_bytes([self.0[24], self.0[25]]) as usize
    }
    pub fn var_crc(&self) -> u32 {
        self.word(28)
    }
    /// Total bytes, from a blob index.
    pub fn blob_size(&self) -> u32 {
        self.word(24)
    }
    pub fn chunk_count(&self) -> u8 {
        self.0[28]
    }
    pub fn chunk_start(&self) -> u8 {
        self.0[29]
    }
    pub fn seal(&mut self) {
        let crc = self.calculate_crc();
        self.0[4..8].copy_from_slice(&crc.to_le_bytes());
    }
    fn calculate_crc(&self) -> u32 {
        crc32(crc32(u32::MAX, &self.0[..4]), &self.0[8..])
    }
    /// `calculateCrc32WithoutValue`, cut to the 24 bits that the hash list keeps.
    pub fn hash(&self) -> u32 {
        let crc = crc32(crc32(crc32(u32::MAX, &self.0[..1]), &self.0[8..24]), &self.0[3..4]);
        crc & 0xff_ffff
    }

    /// `checkHeaderConsistency`: a wrong CRC, type, size or span means a torn or corrupt entry.
    pub fn is_consistent(&self, index: usize) -> bool {
        if self.crc() != self.calculate_crc() {
            return false;
        }
        match self.datatype() {
            ty::U8 | ty::I8 | ty::U16 | ty::I16 | ty::U32 | ty::I32 | ty::U64 | ty::I64 | ty::FLOAT | ty::DOUBLE => {
                self.span() == 1
            }
            ty::BLOB_IDX => {
                let max = 127 * (ENTRY_COUNT - 1) * ENTRY_SIZE;
                self.span() == 1 && self.chunk_index() == CHUNK_ANY && self.blob_size() <= max as u32
            }
            ty::SZ | ty::BLOB | ty::BLOB_DATA => {
                !(self.datatype() == ty::BLOB_DATA && self.chunk_index() == CHUNK_ANY)
                    && self.var_size() <= (ENTRY_COUNT - index - 1) * ENTRY_SIZE
                    && self.span() <= ENTRY_COUNT - index
                    && self.span() == self.var_size().div_ceil(ENTRY_SIZE) + 1
            }
            _ => false,
        }
    }
}
