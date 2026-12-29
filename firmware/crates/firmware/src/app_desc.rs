//! `esp_app_desc_t` of ESP-IDF 6.1, at the start of the image. The bootloader, the update client and the core
//! dump tools read it.
use pm_board::BUILD_DATE;

/// The ESP-IDF release that the settings and data formats follow.
const IDF_VERSION: &str = "6.1.1";
/// 1 for QIO, 3 for DIO. Firmware up to 0.12, which is built on ESP-IDF, refuses an update that has another one.
const FLASH_MODE: u8 = if pm_board::FLASH_QIO { 1 } else { 3 };

#[repr(C)]
pub struct AppDesc {
    magic: u32,
    secure_version: u32,
    reserved1: [u32; 2],
    version: [u8; 32],
    project_name: [u8; 32],
    time: [u8; 16],
    date: [u8; 16],
    idf_version: [u8; 32],
    /// `esptool` fills it in.
    elf_sha256: [u8; 32],
    min_efuse_block_revision: u16,
    max_efuse_block_revision: u16,
    /// Base 2 logarithm.
    mmu_page_size: u8,
    flash_mode: u8,
    reserved2: [u8; 74],
}
const _: () = assert!(size_of::<AppDesc>() == 256);

/// A C string, cut off where C does it.
const fn text<const N: usize>(text: &str) -> [u8; N] {
    let (bytes, mut out, mut i) = (text.as_bytes(), [0; N], 0);
    while i < bytes.len() && i < N - 1 {
        out[i] = bytes[i];
        i += 1;
    }
    out
}

#[unsafe(export_name = "esp_app_desc")]
#[unsafe(link_section = ".flash.appdesc")]
#[used]
static APP_DESC: AppDesc = AppDesc {
    magic: 0xABCD_5432,
    secure_version: 0,
    reserved1: [0; 2],
    version: text(env!("PUBMOTE_GIT_VERSION")),
    project_name: text("PubRemote"),
    time: text(BUILD_DATE.split_at(12).1),
    date: text(BUILD_DATE.split_at(11).0),
    idf_version: text(IDF_VERSION),
    elf_sha256: [0; 32],
    min_efuse_block_revision: 0,
    max_efuse_block_revision: 199,
    mmu_page_size: 16,
    flash_mode: FLASH_MODE,
    reserved2: [0; 74],
};
