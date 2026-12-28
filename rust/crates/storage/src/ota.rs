//! Writes a new firmware image to the free app partition and starts it at the next restart (`esp_ota_*`).
use crate::image;
use pm_hal::{
    EspErr, EspResult,
    flash::{self, Partition, SECTOR_SIZE},
    system,
};

const TAG: &core::ffi::CStr = c"esp_ota_ops";

/// An update in progress. Dropping it is `esp_ota_abort`: the boot selection stays as it was.
pub struct OtaWriter {
    partition: Partition,
    written: u32,
}
impl OtaWriter {
    /// `esp_ota_begin` with `OTA_WITH_SEQUENTIAL_WRITES`: sectors are erased as the data arrives.
    pub fn new(partition: Partition) -> EspResult<Self> {
        if !partition.is_ota_app() {
            return Err(EspErr::INVALID_ARG);
        }
        if flash::running_partition() == Some(partition) {
            return Err(EspErr::OTA_PARTITION_CONFLICT);
        }
        Ok(OtaWriter { partition, written: 0 })
    }
    /// `esp_ota_write`. Blocks for an erase of 45 to 400 ms per 4 KB.
    pub fn write(&mut self, data: &[u8]) -> EspResult {
        let Some(first) = data.first() else { return Ok(()) };
        // The sectors that this data is the first to use.
        let end = self.written + data.len() as u32;
        let erased = self.written.next_multiple_of(SECTOR_SIZE);
        if end > erased {
            self.partition.erase(erased, (end - erased).next_multiple_of(SECTOR_SIZE))?;
        }
        if self.written == 0 && *first != image::MAGIC {
            pm_hal::loge!(TAG, "OTA image has invalid magic byte (expected 0xE9, saw {first:#04x})");
            return Err(EspErr::OTA_VALIDATE_FAILED);
        }
        self.partition.write(self.written, data)?;
        self.written = end;
        Ok(())
    }
    /// `esp_ota_end` and `esp_ota_set_boot_partition`: checks what is in flash, and only then selects it.
    /// ESP-IDF checks the same image a second time before it selects it, which takes seconds and finds nothing new.
    pub fn finish(self) -> EspResult {
        if self.written == 0 {
            return Err(EspErr::INVALID_ARG);
        }
        let Partition { address, size, .. } = self.partition;
        let read = |offset, data: &mut [u8]| self.partition.read(offset, data);
        if image::verify(address, size, &system::chip_version(), read).is_err() {
            pm_hal::loge!(TAG, "New image failed verification");
            return Err(EspErr::OTA_VALIDATE_FAILED);
        }
        flash::set_boot_partition(&self.partition)
    }
}
