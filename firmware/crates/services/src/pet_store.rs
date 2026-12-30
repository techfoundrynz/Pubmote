//! The installed pet: its picture in the `littlefs` partition, everything else in NVS. Call these functions on `Worker`,
//! except for [`pet_install`].
//!
//! There are two files. A new pet goes into the one that is not in use, and NVS selects it at the end. So the old pet
//! stays when anything goes wrong before that, also after a power loss.
use alloc::{format, string::String, vec::Vec};
use pm_core::pets::{PET_BYTES, PET_NAME_MAX, PetPicture};
use pm_hal::{EspErr, EspResult, exec};
use pm_settings::store::{nvs_read_blob, nvs_write_blob};
use pm_storage::{
    fs::{self, File, FsError, OpenMode},
    game_store::game_store_mount,
};

const FOLDER: &str = "/pets";
/// Slot, 1 if the pet is shown, name.
const KEY: &str = "pet";
/// Written at once: a sector of the flash.
const PIECE: usize = 4096;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct InstalledPet {
    slot: u8,
    pub enabled: bool,
    pub name: String,
}
fn path(slot: u8) -> String {
    format!("{FOLDER}/slot{slot}")
}
fn save(slot: u8, enabled: bool, name: &str) -> EspResult {
    let mut value = alloc::vec![slot, enabled.into()];
    value.extend_from_slice(name.as_bytes());
    nvs_write_blob(KEY, &value)
}

pub fn pet_installed() -> Option<InstalledPet> {
    let value = nvs_read_blob(KEY, 2 + PET_NAME_MAX).ok()?;
    let [slot @ 0..=1, enabled, name @ ..] = &value[..] else { return None };
    Some(InstalledPet { slot: *slot, enabled: *enabled != 0, name: String::from_utf8_lossy(name).into_owned() })
}
pub fn pet_picture(pet: &InstalledPet) -> EspResult<PetPicture> {
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(PET_BYTES).map_err(|_| EspErr::NO_MEM)?;
    bytes.resize(PET_BYTES, 0);
    let path = path(pet.slot);
    let read = |bytes: &mut [u8]| File::open(&path, OpenMode::Read)?.read(bytes);
    let complete = game_store_mount() && read(&mut bytes) == Ok(PET_BYTES);
    PetPicture::new(bytes).filter(|_| complete).ok_or(EspErr::NOT_FOUND)
}
/// Replaces the installed pet and shows the new one. Any task: every piece is a job of its own on `Worker`, because the
/// whole file takes seconds.
pub async fn pet_install(name: String, mut picture: PetPicture) -> EspResult {
    if name.len() > PET_NAME_MAX {
        return Err(EspErr::INVALID_ARG);
    }
    let failed = |_: FsError| EspErr::FAIL;
    let (slot, mut file) = exec::on_worker(move || {
        if !game_store_mount() {
            return Err(EspErr::NOT_FOUND);
        }
        let _ = fs::mkdir(FOLDER); // It normally exists.
        let slot = pet_installed().map_or(0, |old| 1 - old.slot);
        Ok((slot, File::open(&path(slot), OpenMode::Write).map_err(failed)?))
    })
    .await?;
    for start in (0..PET_BYTES).step_by(PIECE) {
        // An error closes the file, which must happen on `Worker` too.
        (file, picture) = exec::on_worker(move || {
            let piece = &picture.bytes()[start..PET_BYTES.min(start + PIECE)];
            file.write(piece).map(|()| (file, picture)).map_err(failed)
        })
        .await?;
    }
    exec::on_worker(move || {
        file.close().map_err(failed)?;
        save(slot, true, &name)
    })
    .await
}
pub fn pet_set_enabled(enabled: bool) -> EspResult {
    let pet = pet_installed().ok_or(EspErr::NOT_FOUND)?;
    save(pet.slot, enabled, &pet.name)
}
