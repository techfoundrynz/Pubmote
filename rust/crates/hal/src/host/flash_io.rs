//! A 16 MB flash chip in RAM with the partition table of the firmware. Sectors that were never written take no
//! memory. Unlike the device it is not slow.
use crate::{EspErr, EspResult};
use std::{boxed::Box, collections::BTreeMap, sync::Mutex, vec::Vec};

const SECTOR: u32 = 4096;
const SIZE: u32 = 16 << 20;
/// `firmware/partitions_16MB.csv` as gen_esp32part.py builds it, without the MD5 entry.
const PARTITIONS: [(&str, u8, u8, u32, u32); 6] = [
    ("nvs", 1, 0x02, 0x9000, 0x5000),
    ("otadata", 1, 0x00, 0xE000, 0x2000),
    ("app0", 0, 0x10, 0x1_0000, 0x6F_0000),
    ("app1", 0, 0x11, 0x70_0000, 0x6F_0000),
    ("littlefs", 1, 0x83, 0xDF_0000, 0x20_0000),
    ("coredump", 1, 0x03, 0xFF_0000, 0x1_0000),
];

struct State {
    sectors: BTreeMap<u32, Box<[u8; SECTOR as usize]>>,
    running: u32,
    /// Writes and erases left before all of them fail.
    ops_left: Option<u32>,
}
static STATE: Mutex<State> = Mutex::new(State { sectors: BTreeMap::new(), running: 0x1_0000, ops_left: None });

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if state.sectors.is_empty() {
        let mut sector = Box::new([0xff; SECTOR as usize]);
        for ((name, kind, subtype, address, size), entry) in PARTITIONS.iter().zip(sector.chunks_exact_mut(32)) {
            entry.fill(0);
            entry[..4].copy_from_slice(&[0xAA, 0x50, *kind, *subtype]);
            entry[4..8].copy_from_slice(&address.to_le_bytes());
            entry[8..12].copy_from_slice(&size.to_le_bytes());
            entry[12..12 + name.len()].copy_from_slice(name.as_bytes());
        }
        state.sectors.insert(0x8000 / SECTOR, sector);
    }
    f(&mut state)
}
fn count_op(state: &mut State) -> EspResult {
    match &mut state.ops_left {
        Some(0) => Err(EspErr::FLASH_OP_FAIL),
        Some(n) => {
            *n -= 1;
            Ok(())
        }
        None => Ok(()),
    }
}

pub fn size() -> u32 {
    SIZE
}
pub fn read(address: u32, data: &mut [u8]) -> EspResult {
    with(|s| {
        for (at, byte) in (address..).zip(data) {
            *byte = s.sectors.get(&(at / SECTOR)).map_or(0xff, |sector| sector[(at % SECTOR) as usize]);
        }
    });
    Ok(())
}
pub fn write(address: u32, data: &[u8]) -> EspResult {
    with(|s| {
        count_op(s)?;
        for (at, byte) in (address..).zip(data) {
            let sector = s.sectors.entry(at / SECTOR).or_insert_with(|| Box::new([0xff; SECTOR as usize]));
            sector[(at % SECTOR) as usize] &= byte;
        }
        Ok(())
    })
}
pub fn erase_sector(address: u32) -> EspResult {
    with(|s| {
        count_op(s)?;
        s.sectors.remove(&(address / SECTOR));
        Ok(())
    })
}
pub fn running_address() -> Option<u32> {
    Some(with(|s| s.running))
}

pub mod fake {
    use super::*;
    pub fn reset() {
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        *state = State { sectors: BTreeMap::new(), running: 0x1_0000, ops_left: None };
        drop(state);
        crate::flash::forget_table();
        crate::fs::restart();
    }
    /// Address of the running program, for tests that start from the other OTA slot.
    pub fn set_running_address(address: u32) {
        with(|s| s.running = address);
    }
    /// All writes and erases fail after this many more. `None` repairs the flash.
    pub fn fail_after(ops: Option<u32>) {
        with(|s| s.ops_left = ops);
    }
    /// The content of a range, 0xff where nothing was written.
    pub fn content(address: u32, size: u32) -> Vec<u8> {
        let mut data = std::vec![0; size as usize];
        read(address, &mut data).unwrap();
        data
    }
    /// Replaces a range that starts at a sector.
    pub fn load(address: u32, data: &[u8]) {
        assert_eq!(address % SECTOR, 0);
        with(|s| {
            for (i, part) in data.chunks(SECTOR as usize).enumerate() {
                let mut sector = Box::new([0xff; SECTOR as usize]);
                sector[..part.len()].copy_from_slice(part);
                s.sectors.insert(address / SECTOR + i as u32, sector);
            }
        });
        crate::flash::forget_table();
    }
}
