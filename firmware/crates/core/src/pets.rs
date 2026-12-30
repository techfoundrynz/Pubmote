//! Pets: animated pictures from the Pubmote server, in the form that `api/src/pets.ts` sends.
use crate::{json::Json, update::nesting};
use alloc::{format, string::String, vec::Vec};

/// Size of one frame in pixels.
pub const PET_FRAME: (usize, usize) = (48, 52);
/// Each animation is one row of frames. A short one leaves the last columns empty.
const COLUMNS: usize = 8;
const ROWS: usize = 9;
/// The version, then width and height of a frame, rows, and colors.
pub const PET_HEADER: [u8; 16] = *b"PMPET02\0\x30\0\x34\0\x09\0\0\x01";
/// Behind the header: 256 colors of red, green, blue and alpha, multiplied with their alpha.
const PIXELS: usize = PET_HEADER.len() + 256 * 4;
/// A whole pet. Each pixel has the number of its color.
pub const PET_BYTES: usize = PIXELS + PET_FRAME.0 * COLUMNS * PET_FRAME.1 * ROWS;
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

/// All animations of a pet, as the server sends them and as they are in the flash.
pub struct PetPicture(Vec<u8>);
impl PetPicture {
    pub fn new(bytes: Vec<u8>) -> Option<PetPicture> {
        (bytes.len() == PET_BYTES && bytes.starts_with(&PET_HEADER)).then_some(PetPicture(bytes))
    }
    pub fn bytes(&self) -> &[u8] {
        &self.0
    }
    /// The colors of one frame, line by line.
    pub fn frame(&self, animation: usize, column: usize) -> impl Iterator<Item = [u8; 4]> {
        let ((width, height), line) = (PET_FRAME, PET_FRAME.0 * COLUMNS);
        let (first, colors) = (PIXELS + animation * height * line + column * width, &self.0[PET_HEADER.len()..PIXELS]);
        let lines = (0..height).map(move |y| &self.0[first + y * line..][..width]);
        lines.flatten().map(|color| colors.as_chunks().0[usize::from(*color)])
    }
}
