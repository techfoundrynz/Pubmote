//! NOR flash in RAM, with power failures at any point of a write or erase.
use crate::{EspErr, EspResult};
use std::vec::Vec;

#[derive(Clone)]
pub struct RamFlash {
    pub data: Vec<u8>,
    /// Write and erase operations so far.
    pub ops: u32,
    /// Power fails after this many more operations. The failing one still changes `cut_bytes` bytes, and
    /// every later one fails without an effect.
    pub cut_after: Option<u32>,
    pub cut_bytes: usize,
    pub dead: bool,
}
impl RamFlash {
    pub const fn empty() -> Self {
        RamFlash { data: Vec::new(), ops: 0, cut_after: None, cut_bytes: 0, dead: false }
    }
    pub fn new(size: usize) -> Self {
        RamFlash { data: std::vec![0xff; size], ..Self::empty() }
    }
    pub fn from_image(image: &[u8]) -> Self {
        RamFlash { data: image.to_vec(), ..Self::empty() }
    }
    pub fn restore_power(&mut self) {
        self.cut_after = None;
        self.dead = false;
    }

    fn range(&self, offset: u32, size: usize) -> EspResult<core::ops::Range<usize>> {
        let start = offset as usize;
        let end = start.checked_add(size).filter(|e| *e <= self.data.len()).ok_or(EspErr::INVALID_SIZE)?;
        Ok(start..end)
    }
    /// Counts one operation and returns how many bytes of it take effect.
    fn allowed(&mut self, size: usize) -> usize {
        self.ops += 1;
        match &mut self.cut_after {
            _ if self.dead => 0,
            Some(0) => {
                self.dead = true;
                self.cut_bytes.min(size)
            }
            Some(n) => {
                *n -= 1;
                size
            }
            None => size,
        }
    }
    fn result(&self) -> EspResult {
        if self.dead { Err(EspErr::FLASH_OP_FAIL) } else { Ok(()) }
    }
    pub fn read(&self, offset: u32, data: &mut [u8]) -> EspResult {
        data.copy_from_slice(&self.data[self.range(offset, data.len())?]);
        Ok(())
    }
    pub fn write(&mut self, offset: u32, data: &[u8]) -> EspResult {
        let range = self.range(offset, data.len())?;
        let n = self.allowed(data.len());
        for (old, new) in self.data[range].iter_mut().zip(&data[..n]) {
            *old &= new;
        }
        self.result()
    }
    pub fn erase(&mut self, offset: u32, size: u32) -> EspResult {
        let range = self.range(offset, size as usize)?;
        assert!(offset.is_multiple_of(4096) && size.is_multiple_of(4096), "erase works on whole sectors");
        let n = self.allowed(size as usize);
        self.data[range][..n].fill(0xff);
        self.result()
    }
}
impl crate::nvs_flash::Flash for RamFlash {
    fn size(&self) -> u32 {
        self.data.len() as u32
    }
    fn read(&mut self, offset: u32, data: &mut [u8]) -> EspResult {
        RamFlash::read(self, offset, data)
    }
    fn write(&mut self, offset: u32, data: &[u8]) -> EspResult {
        assert!(offset.is_multiple_of(4) && data.len().is_multiple_of(4), "the device writes whole words");
        RamFlash::write(self, offset, data)
    }
    fn erase(&mut self, offset: u32, size: u32) -> EspResult {
        RamFlash::erase(self, offset, size)
    }
}
