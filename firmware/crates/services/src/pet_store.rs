//! The installed pet: its picture in the `littlefs` partition, everything else in NVS. Call these functions on `Worker`,
//! except for [`pet_install`].
//!
//! There are two files. A new pet goes into the one that is not in use, and NVS selects it at the end. So the old pet
//! stays when anything goes wrong before that, also after a power loss. Only if there is no room for both, it goes first.
use alloc::{format, string::String, sync::Arc, vec::Vec};
use pm_core::pets::{PET_FILE_MAX, PET_ID_MAX, PET_NAME_MAX, PetDecoder, PetPicture};
use pm_hal::{EspErr, EspResult, exec, task};
use pm_settings::store::{nvs_read_blob, nvs_write_blob};
use pm_storage::{
    fs::{self, File, FsError, OpenMode},
    game_store::game_store_mount,
};

const FOLDER: &str = "/pets";
/// Slot, 1 if the pet is shown, name, 0, id.
const KEY: &str = "pet";
/// Written at once: a sector of the flash.
const PIECE: usize = 4096;
/// What littlefs itself may need for a file.
const SPARE: usize = 32 * 1024;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct InstalledPet {
    slot: u8,
    pub enabled: bool,
    pub name: String,
    pub id: String,
}
fn path(slot: u8) -> String {
    format!("{FOLDER}/slot{slot}")
}
fn save(slot: u8, enabled: bool, name: &str, id: &str) -> EspResult {
    nvs_write_blob(KEY, &[&[slot, enabled.into()], name.as_bytes(), &[0], id.as_bytes()].concat())
}

pub fn pet_installed() -> Option<InstalledPet> {
    let value = nvs_read_blob(KEY, 2 + PET_NAME_MAX + 1 + PET_ID_MAX).ok()?;
    let [slot @ 0..=1, enabled, text @ ..] = &value[..] else { return None };
    let (name, id) = core::str::from_utf8(text).ok()?.split_once('\0')?;
    Some(InstalledPet { slot: *slot, enabled: *enabled != 0, name: name.into(), id: id.into() })
}
pub fn pet_picture(pet: &InstalledPet) -> EspResult<PetPicture> {
    if !game_store_mount() {
        return Err(EspErr::NOT_FOUND);
    }
    let path = path(pet.slot);
    let size = fs::stat(&path).map_or(0, |file| file.size as usize).min(PET_FILE_MAX);
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(size).map_err(|_| EspErr::NO_MEM)?;
    bytes.resize(size, 0);
    let mut file = File::open(&path, OpenMode::Read).map_err(|_| EspErr::NOT_FOUND)?;
    let mut decoder = PetDecoder::new().ok_or(EspErr::NO_MEM)?;
    for start in (0..size).step_by(PIECE) {
        let end = size.min(start + PIECE);
        file.read(&mut bytes[start..end]).map_err(|_| EspErr::NOT_FOUND)?;
        decoder.read(&bytes[..end]).ok_or(EspErr::NOT_FOUND)?;
        // It takes about a second.
        task::delay_ms(1);
    }
    decoder.finish().ok_or(EspErr::NOT_FOUND)
}
/// Replaces the installed pet and shows the new one. `file` is as from the server. Any task: every piece is a job of its
/// own on `Worker`, because the whole file takes seconds.
pub async fn pet_install(name: String, id: String, file: Arc<Vec<u8>>) -> EspResult {
    if name.len() > PET_NAME_MAX || id.len() > PET_ID_MAX {
        return Err(EspErr::INVALID_ARG);
    }
    let failed = |_: FsError| EspErr::FAIL;
    let size = file.len();
    let (slot, mut target) = exec::on_worker(move || {
        if !game_store_mount() {
            return Err(EspErr::NOT_FOUND);
        }
        let _ = fs::mkdir(FOLDER); // It normally exists.
        let slot = pet_installed().map_or(0, |old| 1 - old.slot);
        // What an install that was interrupted has left.
        let _ = fs::remove(&path(slot));
        let (total, used) = fs::info().map_err(failed)?;
        if ((total - used) as usize) < size + SPARE {
            let _ = fs::remove(&path(1 - slot));
        }
        Ok((slot, File::open(&path(slot), OpenMode::Write).map_err(failed)?))
    })
    .await?;
    for start in (0..size).step_by(PIECE) {
        let file = file.clone();
        // An error closes the file, which must happen on `Worker` too.
        target = exec::on_worker(move || {
            target.write(&file[start..size.min(start + PIECE)]).map(|()| target).map_err(failed)
        })
        .await?;
    }
    exec::on_worker(move || {
        target.close().map_err(failed)?;
        save(slot, true, &name, &id)?;
        // Leaves the room to the games.
        let _ = fs::remove(&path(1 - slot));
        Ok(())
    })
    .await
}
pub fn pet_set_enabled(enabled: bool) -> EspResult {
    let pet = pet_installed().ok_or(EspErr::NOT_FOUND)?;
    save(pet.slot, enabled, &pet.name, &pet.id)
}
