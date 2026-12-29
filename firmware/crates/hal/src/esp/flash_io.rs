//! The SPI flash chip. See `flash.rs` for the rules.
//!
//! `esp_hal::flash` turns off the caches and the interrupts of this core, and stops the other core in a loop in
//! internal RAM. So tasks there may have their stack in PSRAM, only the calling task may not.
use crate::{EspErr, EspResult, sync::Mutex};
use esp_hal::{
    Blocking,
    flash::{Config, Error, Flash, flash_mmu_drom_entries, flash_mmu_entry_offset},
    peripherals::FLASH,
};

/// One operation, and so the time without interrupts, handles at most this much.
const CHUNK: usize = 512;
struct Driver {
    flash: Option<Flash<'static, Blocking>>,
    /// The hardware needs whole words in internal RAM. This static is there.
    buffer: [u32; CHUNK / 4],
}
static DRIVER: Mutex<Driver> = Mutex::new(Driver { flash: None, buffer: [0; CHUNK / 4] });

fn error(error: Error) -> EspErr {
    match error {
        Error::IoTimeout => EspErr::FLASH_OP_TIMEOUT,
        _ => EspErr::FLASH_OP_FAIL,
    }
}
/// The stack is not readable without the cache if it is in PSRAM. ESP-IDF stops in this case too.
fn check_stack() {
    let marker = 0u8;
    let address = &raw const marker as usize;
    let internal = 0x3FC8_8000..0x3FD0_0000;
    assert!(internal.contains(&address), "flash access from a task with its stack in PSRAM");
}
fn with<R>(f: impl FnOnce(&mut Flash<'static, Blocking>, &mut [u32; CHUNK / 4]) -> EspResult<R>) -> EspResult<R> {
    check_stack();
    let mut driver = DRIVER.lock();
    let Driver { flash, buffer } = &mut *driver;
    let flash = match flash {
        Some(flash) => flash,
        // SAFETY: only this module uses the flash peripheral, and only once.
        None => flash.insert(Flash::new(unsafe { FLASH::steal() }, Config::default()).map_err(|_| EspErr::NOT_FOUND)?),
    };
    super::wdt::before_flash_operation();
    f(flash, buffer)
}
fn bytes(words: &mut [u32]) -> &mut [u8] {
    // SAFETY: every bit pattern is valid for both types, and u8 has no alignment.
    unsafe { core::slice::from_raw_parts_mut(words.as_mut_ptr().cast(), size_of_val(words)) }
}
/// Splits a range into parts for the buffer: start of the part in words, its length in bytes, and how many
/// bytes at its start and in total belong to the range.
fn parts(address: u32, len: usize) -> impl Iterator<Item = (u32, usize, usize, core::ops::Range<usize>)> {
    let mut done = 0;
    core::iter::from_fn(move || {
        if done == len {
            return None;
        }
        let at = address + done as u32;
        // Parts end at multiples of CHUNK, so a write never crosses a 256-byte page more than needed.
        let start = at & !3;
        let skip = (at - start) as usize;
        let room = CHUNK - start as usize % CHUNK - skip;
        let n = room.min(len - done);
        let part = done..done + n;
        done += n;
        Some((start, (skip + n).div_ceil(4), skip, part))
    })
}

pub fn size() -> u32 {
    with(|flash, _| Ok(flash.capacity() as u32)).unwrap_or(0)
}
pub fn read(address: u32, data: &mut [u8]) -> EspResult {
    for (start, words, skip, part) in parts(address, data.len()) {
        with(|flash, buffer| {
            flash.read(start, &mut buffer[..words]).map_err(error)?;
            data[part.clone()].copy_from_slice(&bytes(buffer)[skip..][..part.len()]);
            Ok(())
        })?;
    }
    Ok(())
}
pub fn write(address: u32, data: &[u8]) -> EspResult {
    for (start, words, skip, part) in parts(address, data.len()) {
        with(|flash, buffer| {
            // Writing 0xff changes nothing, so it can fill up the first and last word.
            buffer[..words].fill(u32::MAX);
            bytes(buffer)[skip..][..part.len()].copy_from_slice(&data[part]);
            // SAFETY: the callers write to the data partitions and the OTA slot that is not running. Nothing of
            // the running program is mapped from there.
            unsafe { flash.write(start, &buffer[..words]) }.map_err(error)
        })?;
    }
    Ok(())
}
pub fn erase_sector(address: u32) -> EspResult {
    // SAFETY: as in `write`.
    with(|flash, _| unsafe { flash.erase(address, address + 4096) }.map_err(error))
}
/// Flash address of the running program. The bootloader leaves the first page of the program in the last entry
/// of the data window.
pub fn running_address() -> Option<u32> {
    flash_mmu_entry_offset(flash_mmu_drom_entries().end - 1)
}
