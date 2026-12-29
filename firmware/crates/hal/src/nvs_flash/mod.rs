//! The NVS library: key-value pairs in flash, compatible with `nvs_flash` of ESP-IDF. It has the same flash
//! format, the same order of flash operations and the same error codes. It follows `components/nvs_flash` of
//! ESP-IDF 6.1 closely, so the two can be compared, as `tests/nvs.rs` does.
//!
//! Firmware up to 0.12, which is built on ESP-IDF, can read what this writes, and the reverse. Not included: NVS
//! encryption, read-only partitions and floating point values, which the firmware does not use.
//!
//! Works on any [`Flash`]: the device uses the `nvs` partition, the tests a RAM image.
mod item;
mod page;
mod page_manager;
mod storage;

use crate::{EspErr, EspResult, NvsType, NvsValue};
use alloc::{string::String, vec::Vec};
use item::{c_str, ty};
use page::{ENTRY_COUNT, ENTRY_SIZE};
use storage::Storage;

/// One NVS partition. Offsets are relative to its start and all writes are multiples of 4 bytes.
pub trait Flash {
    fn size(&self) -> u32;
    fn read(&mut self, offset: u32, data: &mut [u8]) -> EspResult;
    /// Can only clear bits, like NOR flash.
    fn write(&mut self, offset: u32, data: &[u8]) -> EspResult;
    /// Sets whole 4096-byte sectors to 0xff.
    fn erase(&mut self, offset: u32, size: u32) -> EspResult;
}

/// `nvs_stats_t`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Stats {
    pub used_entries: usize,
    pub free_entries: usize,
    /// Free entries without the page that is always kept free.
    pub available_entries: usize,
    pub total_entries: usize,
    pub namespace_count: usize,
}

fn type_code(t: NvsType) -> u8 {
    match t {
        NvsType::U8 => ty::U8,
        NvsType::I8 => ty::I8,
        NvsType::U16 => ty::U16,
        NvsType::I16 => ty::I16,
        NvsType::U32 => ty::U32,
        NvsType::I32 => ty::I32,
        NvsType::U64 => ty::U64,
        NvsType::I64 => ty::I64,
        NvsType::Str => ty::SZ,
        NvsType::Blob => ty::BLOB,
    }
}
fn type_from_code(code: u8) -> Option<NvsType> {
    use NvsType::*;
    if matches!(code, ty::BLOB_IDX | ty::BLOB_DATA) {
        return Some(Blob);
    }
    [U8, I8, U16, I16, U32, I32, U64, I64, Str, Blob].into_iter().find(|t| type_code(*t) == code)
}

/// The NVS library on one partition.
pub struct NvsFlash<F> {
    pub flash: F,
    storage: Option<Storage>,
}

impl<F: Flash> NvsFlash<F> {
    pub const fn new(flash: F) -> Self {
        NvsFlash { flash, storage: None }
    }

    /// `nvs_flash_init`. Does nothing if already initialized.
    pub fn init(&mut self) -> EspResult {
        if self.storage.is_none() {
            self.storage = Some(Storage::init(&mut self.flash)?);
        }
        Ok(())
    }
    /// `nvs_flash_deinit`: forgets the RAM state. Everything is already in flash.
    pub fn deinit(&mut self) {
        self.storage = None;
    }
    /// `nvs_flash_erase`. Everything fails with `NVS_NOT_INITIALIZED` afterwards, until [`init`](Self::init).
    pub fn erase(&mut self) -> EspResult {
        self.deinit();
        self.flash.erase(0, self.flash.size())
    }

    fn open(&mut self, namespace: &str, write: bool) -> EspResult<(&mut Storage, &mut F, u8)> {
        let storage = self.storage.as_mut().ok_or(EspErr::NVS_NOT_INITIALIZED)?;
        let ns = storage.open_namespace(&mut self.flash, c_str(namespace.as_bytes()), write)?;
        Ok((storage, &mut self.flash, ns))
    }

    /// `nvs_open`. Writing creates a missing namespace. The other functions do this themselves.
    pub fn open_namespace(&mut self, namespace: &str, write: bool) -> EspResult {
        self.open(namespace, write).map(|_| ())
    }

    /// `nvs_find_key`.
    pub fn find_key(&mut self, namespace: &str, key: &str) -> EspResult<NvsType> {
        let (storage, flash, ns) = self.open(namespace, false)?;
        let code = storage.find_key(flash, ns, key.as_bytes())?;
        type_from_code(code).ok_or(EspErr::NVS_TYPE_MISMATCH)
    }

    /// `nvs_get_*`. A value of another type gives `NVS_NOT_FOUND`, as in ESP-IDF.
    pub fn get(&mut self, namespace: &str, key: &str, t: NvsType) -> EspResult<NvsValue> {
        let bytes = self.get_bytes(namespace, key, t)?;
        macro_rules! int {
            ($v:ident, $t:ty) => {
                NvsValue::$v(<$t>::from_le_bytes(bytes[..].try_into().unwrap()))
            };
        }
        Ok(match t {
            NvsType::U8 => int!(U8, u8),
            NvsType::I8 => int!(I8, i8),
            NvsType::U16 => int!(U16, u16),
            NvsType::I16 => int!(I16, i16),
            NvsType::U32 => int!(U32, u32),
            NvsType::I32 => int!(I32, i32),
            NvsType::U64 => int!(U64, u64),
            NvsType::I64 => int!(I64, i64),
            NvsType::Str => NvsValue::Str(String::from_utf8_lossy(c_str(&bytes)).into_owned()),
            NvsType::Blob => NvsValue::Blob(bytes),
        })
    }
    /// The stored bytes of a value. A string includes its terminating zero.
    pub fn get_bytes(&mut self, namespace: &str, key: &str, t: NvsType) -> EspResult<Vec<u8>> {
        let (storage, flash, ns) = self.open(namespace, false)?;
        storage.read_item(flash, ns, type_code(t), key.as_bytes())
    }

    /// `nvs_set_*`. Creates the namespace, and replaces a value of any type. The value is in flash on return.
    pub fn set(&mut self, namespace: &str, key: &str, value: &NvsValue) -> EspResult {
        let mut write = |code, data: &[u8]| {
            let (storage, flash, ns) = self.open(namespace, true)?;
            storage.write_item(flash, ns, code, key.as_bytes(), data)
        };
        match value {
            NvsValue::U8(v) => write(ty::U8, &v.to_le_bytes()),
            NvsValue::I8(v) => write(ty::I8, &v.to_le_bytes()),
            NvsValue::U16(v) => write(ty::U16, &v.to_le_bytes()),
            NvsValue::I16(v) => write(ty::I16, &v.to_le_bytes()),
            NvsValue::U32(v) => write(ty::U32, &v.to_le_bytes()),
            NvsValue::I32(v) => write(ty::I32, &v.to_le_bytes()),
            NvsValue::U64(v) => write(ty::U64, &v.to_le_bytes()),
            NvsValue::I64(v) => write(ty::I64, &v.to_le_bytes()),
            NvsValue::Str(v) => {
                let mut data = c_str(v.as_bytes()).to_vec();
                data.push(0);
                write(ty::SZ, &data)
            }
            NvsValue::Blob(v) => write(ty::BLOB, v),
        }
    }
    /// `nvs_erase_key`.
    pub fn erase_key(&mut self, namespace: &str, key: &str) -> EspResult {
        let (storage, flash, ns) = self.open(namespace, true)?;
        storage.erase_item(flash, ns, key.as_bytes())
    }
    /// `nvs_erase_all`: removes every key of one namespace.
    pub fn erase_namespace(&mut self, namespace: &str) -> EspResult {
        let (storage, flash, ns) = self.open(namespace, true)?;
        storage.erase_namespace(flash, ns)
    }

    /// Namespace, key and type of every stored value.
    pub fn entries(&mut self) -> Vec<(String, String, NvsType)> {
        let mut list = Vec::new();
        if let Some(storage) = &mut self.storage {
            let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
            storage.entries(&mut self.flash, |ns, key, code| {
                list.extend(type_from_code(code).map(|t| (text(ns), text(key), t)));
            });
        }
        list
    }
    /// `nvs_get_stats`.
    pub fn stats(&self) -> EspResult<Stats> {
        self.storage.as_ref().ok_or(EspErr::NVS_NOT_INITIALIZED)?.stats()
    }
}
