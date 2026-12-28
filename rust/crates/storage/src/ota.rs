//! Writes a new firmware image to the free app partition and starts it at the next restart (`esp_ota_*`).
use crate::image;
use alloc::vec;
use pm_hal::{
    EspErr, EspResult, exec,
    flash::{self, Partition, SECTOR_SIZE},
    system,
    time::delay_ticks,
};

const TAG: &core::ffi::CStr = c"esp_ota_ops";

/// The check of 4 MB takes seconds. After this many pieces, about 30 ms, the idle context gets a turn, because its
/// watchdog waits for no more than 5 s.
const READS_BEFORE_PAUSE: u32 = 16;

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
    ///
    /// Reads the image in jobs of 4 KB on `Worker`, so other saves can run in between, and hashes on the caller's
    /// executor or thread.
    pub async fn finish(self) -> EspResult {
        if self.written == 0 {
            return Err(EspErr::INVALID_ARG);
        }
        let partition = self.partition;
        let mut reads = 0u32;
        let read = async |offset, data: &mut [u8]| {
            let mut piece = vec![0; data.len()];
            piece = exec::on_worker(move || partition.read(offset, &mut piece).map(|()| piece)).await?;
            data.copy_from_slice(&piece);
            reads += 1;
            if reads.is_multiple_of(READS_BEFORE_PAUSE) {
                delay_ticks(1).await;
            }
            Ok(())
        };
        if image::verify(partition.address, partition.size, &system::chip_version(), read).await.is_err() {
            pm_hal::loge!(TAG, "New image failed verification");
            return Err(EspErr::OTA_VALIDATE_FAILED);
        }
        exec::on_worker(move || flash::set_boot_partition(&partition)).await
    }
}
