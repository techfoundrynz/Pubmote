//! Pets: animated pictures from the Pubmote server, in the form that `api/src/pets.ts` sends.
use crate::{json::Json, update::nesting};
use alloc::{format, string::String};

/// Size of one frame in pixels.
pub const PET_FRAME: (u32, u32) = (48, 52);
/// Each animation is one row of frames. A short one leaves the last columns empty.
pub const PET_COLUMNS: u32 = 8;
pub const PET_ROWS: usize = 9;
/// Pixels are red, green, blue and alpha.
pub const PET_ROW_BYTES: usize = (PET_FRAME.0 * PET_COLUMNS * PET_FRAME.1 * 4) as usize;
/// The remote only keeps the first rows: standing still and running to the right.
pub const PET_KEPT_ROWS: usize = 2;
/// In front of the pixels: the version, then width and height of a frame, rows, and milliseconds for each frame.
pub const PET_HEADER: [u8; 16] = *b"PMPET01\0\x30\0\x34\0\x09\0\x04\x01";
/// Longest name in bytes.
pub const PET_NAME_MAX: usize = 64;

/// The server lists one pet on each page.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Pet {
    pub id: String,
    pub name: String,
    pub pages: u32,
}

pub fn catalog_url(server: &str, page: u32) -> String {
    format!("{server}/pets/catalog?page={page}&pageSize=1")
}
pub fn pet_url(server: &str, id: &str) -> String {
    format!("{server}/pets/{id}.pet")
}
/// `None` if this is not what the server should send.
pub fn parse_catalog(text: &str) -> Option<Pet> {
    // The JSON reader is recursive.
    if nesting(text) > 8 {
        return None;
    }
    let root = Json::parse(text)?;
    let pages = root.get("pages")?.as_number().filter(|pages| (1.0..=10_000.0).contains(pages))?;
    let pet = root.get("pets")?.as_array()?.first()?;
    let (id, name) = (pet.get("id")?.as_str()?, pet.get("name")?.as_str()?);
    // The id becomes a part of an address.
    let valid = (1..=80).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c));
    // The fonts have no other characters.
    let shown = (1..=PET_NAME_MAX).contains(&name.len()) && name.bytes().all(|c| (b' '..=b'~').contains(&c));
    (valid && shown).then(|| Pet { id: id.into(), name: name.into(), pages: pages as u32 })
}
