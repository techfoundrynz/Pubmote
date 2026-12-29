//! The check of a firmware image, as `esp_image_verify` does it for the ESP32-S3 without secure boot. The
//! bootloader makes the same checks, so an image that passes here also starts.
use alloc::vec;
use pm_hal::{ChipVersion, EspErr, EspResult};
use sha2::{Digest, Sha256};

const TAG: &core::ffi::CStr = c"esp_image";
/// First byte of every image.
pub const MAGIC: u8 = 0xE9;
const CHIP_ID_ESP32S3: u16 = 9;
const HEADER_LEN: u32 = 24;
const SEGMENT_HEADER_LEN: u32 = 8;
const MAX_SEGMENTS: u8 = 16;
const MAX_SIZE: u32 = 16 << 20;
const MMU_PAGE: u32 = 0x1_0000;
const HASH_LEN: u32 = 32;
/// Offset of `min_efuse_blk_rev_full` in `esp_app_desc_t`, which starts the first segment.
const BLOCK_REVISIONS: u32 = 176;

/// Checks the image at the start of a partition at flash address `address`, and gives its length.
/// `read` gets offsets from the start of the partition and at most 4 KB at a time.
pub async fn verify(
    address: u32,
    size: u32,
    chip: &ChipVersion,
    mut read: impl AsyncFnMut(u32, &mut [u8]) -> EspResult,
) -> EspResult<u32> {
    if size > MAX_SIZE {
        pm_hal::loge!(TAG, "partition size {size:#x} invalid, larger than 16MB");
        return Err(EspErr::INVALID_ARG);
    }
    let mut header = [0; HEADER_LEN as usize];
    read(0, &mut header).await?;
    let mut hash = (header[23] != 0).then(Sha256::new);
    let mut add_to_hash = |data: &[u8]| hash.iter_mut().for_each(|h| h.update(data));
    add_to_hash(&header);
    check_header(address, &header, chip)?;

    let mut buffer = vec![0; 4096];
    let mut checksum = 0xEF;
    let mut at = HEADER_LEN;
    for index in 0..header[1] {
        let mut segment = [0; SEGMENT_HEADER_LEN as usize];
        read(at, &mut segment).await?;
        add_to_hash(&segment);
        at += SEGMENT_HEADER_LEN;
        let load_address = u32::from_le_bytes([segment[0], segment[1], segment[2], segment[3]]);
        let len = u32::from_le_bytes([segment[4], segment[5], segment[6], segment[7]]);
        check_segment(index, load_address, len, address + at)?;
        if len > size.saturating_sub(at) {
            // ESP-IDF first reads on behind the partition, and fails at the end.
            pm_hal::loge!(TAG, "Segment {index} doesn't fit in partition length {size}");
            return Err(EspErr::IMAGE_INVALID);
        }
        if index == 0 && len > 0 {
            let mut limits = [0; 4];
            read(at + BLOCK_REVISIONS, &mut limits).await?;
            check_block_revision(u16_at(&limits, 0), u16_at(&limits, 2), chip)?;
        }
        let end = at + len;
        while at < end {
            let part = (end - at).min(buffer.len() as u32);
            let data = &mut buffer[..part as usize];
            read(at, data).await?;
            checksum = data.iter().fold(checksum, |sum, byte| sum ^ byte);
            add_to_hash(data);
            at += part;
        }
    }
    // The checksum is the last byte of a 16-byte block.
    let mut padding = [0; 16];
    let padding = &mut padding[..16 - at as usize % 16];
    read(at, padding).await?;
    add_to_hash(padding);
    at += padding.len() as u32;
    let stored = padding[padding.len() - 1];
    if stored != checksum {
        pm_hal::loge!(TAG, "Checksum failed. Calculated {checksum:#x} read {stored:#x}");
        return Err(EspErr::IMAGE_INVALID);
    }
    if let Some(hash) = hash {
        let mut stored = [0; HASH_LEN as usize];
        read(at, &mut stored).await?;
        at += HASH_LEN;
        if at <= size && hash.finalize()[..] != stored {
            pm_hal::loge!(TAG, "Image hash failed - image is corrupt");
            return Err(EspErr::IMAGE_INVALID);
        }
    }
    if at > size {
        pm_hal::loge!(TAG, "Image length {at} doesn't fit in partition length {size}");
        return Err(EspErr::IMAGE_INVALID);
    }
    Ok(at)
}

fn u16_at(data: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([data[at], data[at + 1]])
}
/// `verify_image_header` and `bootloader_common_check_chip_validity`.
fn check_header(address: u32, header: &[u8; HEADER_LEN as usize], chip: &ChipVersion) -> EspResult {
    if header[0] != MAGIC {
        pm_hal::loge!(TAG, "image at {address:#x} has invalid magic byte (nothing flashed here?)");
        return Err(EspErr::IMAGE_INVALID);
    }
    let chip_id = u16_at(header, 12);
    if chip_id != CHIP_ID_ESP32S3 {
        pm_hal::loge!(c"boot_comm", "mismatch chip ID, expected {CHIP_ID_ESP32S3}, found {chip_id}");
        return Err(EspErr::FAIL);
    }
    let (min, max, found) = (u16_at(header, 15), u16_at(header, 17), chip.revision);
    let failed = |sign, limit| {
        pm_hal::loge!(
            c"boot_comm",
            "chip revision check failed. Required {sign} v{}.{}, found v{}.{}.",
            limit / 100,
            limit % 100,
            found / 100,
            found % 100
        );
        Err(EspErr::FAIL)
    };
    if found < min {
        return failed(">=", min);
    }
    if is_set(max) && found > max && !chip.ignore_max_revision {
        return failed("<=", max);
    }
    if header[1] > MAX_SEGMENTS {
        pm_hal::loge!(TAG, "image at {address:#x} segment count {} exceeds max {MAX_SEGMENTS}", header[1]);
        return Err(EspErr::IMAGE_INVALID);
    }
    Ok(())
}
/// `IS_FIELD_SET`.
fn is_set(revision: u16) -> bool {
    revision != 0 && revision != u16::MAX
}
/// `bootloader_common_check_efuse_blk_validity`.
fn check_block_revision(min: u16, max: u16, chip: &ChipVersion) -> EspResult {
    let found = chip.block_revision;
    let failed = |sign, limit| {
        pm_hal::loge!(
            c"boot_comm",
            "Image requires efuse blk rev {sign} v{}.{}, but chip is v{}.{}",
            limit / 100,
            limit % 100,
            found / 100,
            found % 100
        );
        Err(EspErr::FAIL)
    };
    if is_set(min) && found < min {
        return failed(">=", min);
    }
    if is_set(max) && found > max && !chip.ignore_max_block_revision {
        return failed("<=", max);
    }
    Ok(())
}
/// `verify_segment_header`. `data_address` is the flash address of the segment's data.
fn check_segment(index: u8, load_address: u32, len: u32, data_address: u32) -> EspResult {
    if !len.is_multiple_of(4) || len >= MAX_SIZE {
        pm_hal::loge!(TAG, "invalid segment length {len:#x}");
        return Err(EspErr::IMAGE_INVALID);
    }
    // These run from flash through the cache, which maps whole pages.
    let mapped = matches!(load_address, 0x3C00_0000..0x3E00_0000 | 0x4200_0000..0x4400_0000);
    if mapped && data_address % MMU_PAGE != load_address % MMU_PAGE {
        pm_hal::loge!(
            TAG,
            "Segment {index} load address {load_address:#010x}, doesn't match data {data_address:#010x}"
        );
        return Err(EspErr::IMAGE_INVALID);
    }
    let kind = if mapped { "map" } else { "" };
    pm_hal::logi!(
        TAG,
        "segment {index}: paddr={data_address:08x} vaddr={load_address:08x} size={len:05x}h ({len:6}) {kind}"
    );
    Ok(())
}
