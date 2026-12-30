//! Pets: animated pictures from the Pubmote server. `api/src/pets.ts` makes them for the size of the screen.
use crate::{json::Json, pet_player::Animation, update::nesting};
use alloc::{boxed::Box, format, string::String, vec::Vec};
use miniz_oxide::inflate::{
    TINFLStatus,
    core::{DecompressorOxide, decompress, inflate_flags::*},
};

/// Size of one frame in pixels. The pages show it as it is, because enlarging or shrinking it would look bad. The server
/// has steps of 12 by 13, up to 192 by 208.
pub const PET_FRAME: (usize, usize) = {
    let percent = if pm_board::UI_SHAPE == 1 { 45 } else { 37 };
    let steps = pm_board::HOR_RES as usize * percent / 100 / 13;
    (steps * 12, steps * 13)
};
/// Each animation is one row of frames. A short one leaves the last columns empty.
const COLUMNS: usize = 8;
const LINE: usize = COLUMNS * PET_FRAME.0;
/// Number of frames before each animation.
const fn frames_before(animation: usize) -> usize {
    let (mut sum, mut i) = (0, 0);
    while i < animation {
        sum += Animation::ALL[i].frames();
        i += 1;
    }
    sum
}
/// Longest file that the server sends.
pub const PET_FILE_MAX: usize = 1024 * 1024;
/// Longest name in bytes.
pub const PET_NAME_MAX: usize = 64;
/// Longest id in bytes.
pub const PET_ID_MAX: usize = 80;

/// The server lists one pet on each page.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Pet {
    pub id: String,
    pub name: String,
    pub pages: u32,
}

/// An empty `search` finds all pets.
pub fn catalog_url(server: &str, search: &str, page: u32) -> String {
    let mut url = format!("{server}/pets/catalog?page={page}&pageSize=1&q=");
    for byte in search.bytes() {
        if byte.is_ascii_alphanumeric() { url.push(byte.into()) } else { url += &format!("%{byte:02X}") }
    }
    url
}
pub fn pet_url(server: &str, id: &str) -> String {
    format!("{server}/pets/{}/{id}.png", PET_FRAME.0)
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
    let valid =
        (1..=PET_ID_MAX).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c));
    // The fonts have no other characters.
    let shown = (1..=PET_NAME_MAX).contains(&name.len()) && name.bytes().all(|c| (b' '..=b'~').contains(&c));
    (valid && shown).then(|| Pet { id: id.into(), name: name.into(), pages: pages as u32 })
}

/// The animations of a pet.
pub struct PetPicture {
    /// Red, green, blue and alpha, multiplied with their alpha.
    colors: Box<[[u8; 4]; 256]>,
    /// All frames that an animation has, one after the other. Each pixel has the number of its color.
    pixels: Vec<u8>,
}
impl PetPicture {
    /// The colors of one frame, line by line. The first animation instead of one that is not there yet.
    pub fn frame(&self, animation: Animation, column: usize) -> impl Iterator<Item = [u8; 4]> {
        let size = PET_FRAME.0 * PET_FRAME.1;
        let first = size * (frames_before(animation as usize) + column);
        let first = if first < self.pixels.len() { first } else { 0 };
        self.pixels[first..][..size].iter().map(|color| self.colors[usize::from(*color)])
    }
}

/// Unpacks the PNG while it arrives.
pub struct PetDecoder {
    picture: PetPicture,
    /// Only one. In a `Box` it would be on the stack first, with 10 KB.
    inflater: Vec<DecompressorOxide>,
    /// The last 32 KB that came out of `inflater`, which needs them, and where the next byte goes.
    window: Vec<u8>,
    end: usize,
    /// The next byte of the file.
    at: usize,
    /// So many bytes from there are pixels.
    packed: usize,
    /// Two lines of the picture, each behind the number of its filter: the one that arrives, and the one above.
    line: Vec<u8>,
    above: Vec<u8>,
    lines: usize,
}
impl PetDecoder {
    /// `None` without memory.
    pub fn new() -> Option<PetDecoder> {
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(frames_before(Animation::ALL.len()) * PET_FRAME.0 * PET_FRAME.1).ok()?;
        let mut inflater = Vec::with_capacity(1);
        inflater.resize_with(1, DecompressorOxide::default);
        Some(PetDecoder {
            picture: PetPicture { colors: Box::new([[0, 0, 0, 255]; 256]), pixels },
            inflater,
            window: alloc::vec![0; 32 * 1024],
            end: 0,
            at: 8,
            packed: 0,
            line: Vec::with_capacity(1 + LINE),
            above: alloc::vec![0; 1 + LINE],
            lines: 0,
        })
    }
    /// Reads on in `file`, which has grown since the last call. `None` if this is not what the server should send.
    pub fn read(&mut self, file: &[u8]) -> Option<()> {
        while !self.has(Animation::Review) {
            if self.packed > 0 {
                let new = file.get(self.at..)?;
                if new.is_empty() {
                    break;
                }
                let used = self.packed.min(new.len());
                self.inflate(&new[..used])?;
                self.at += used;
                self.packed -= used;
                // Behind them is a checksum.
                self.at += if self.packed == 0 { 4 } else { 0 };
                continue;
            }
            let Some(head) = file.get(self.at..self.at + 8) else { break };
            let length = u32::from_be_bytes(*head.first_chunk()?) as usize;
            if length > PET_FILE_MAX {
                return None;
            }
            if &head[4..] == b"IDAT" {
                (self.at, self.packed) = (self.at + 8, length);
                continue;
            }
            let Some(data) = file.get(self.at + 8..self.at + 8 + length) else { break };
            match &head[4..] {
                // The width, 8 bits, a palette, and not interlaced.
                b"IHDR" if data[..4] != (LINE as u32).to_be_bytes() || data[8..] != [8, 3, 0, 0, 0] => return None,
                b"PLTE" => {
                    for (color, new) in self.picture.colors.iter_mut().zip(data.as_chunks::<3>().0) {
                        color[..3].copy_from_slice(new);
                    }
                }
                b"tRNS" => {
                    for (color, alpha) in self.picture.colors.iter_mut().zip(data) {
                        *color = color.map(|part| ((u16::from(part) * u16::from(*alpha) + 127) / 255) as u8);
                    }
                }
                _ => {}
            }
            self.at += 12 + length;
        }
        Some(())
    }
    fn inflate(&mut self, mut packed: &[u8]) -> Option<()> {
        let flags = TINFL_FLAG_PARSE_ZLIB_HEADER | TINFL_FLAG_HAS_MORE_INPUT;
        while !self.has(Animation::Review) {
            let (status, used, count) = decompress(&mut self.inflater[0], packed, &mut self.window, self.end, flags);
            packed = &packed[used..];
            let mut new = self.end..self.end + count;
            self.end = new.end % self.window.len();
            while !new.is_empty() && !self.has(Animation::Review) {
                let part = new.len().min(1 + LINE - self.line.len());
                self.line.extend_from_slice(&self.window[new.start..][..part]);
                new.start += part;
                if self.line.len() == 1 + LINE {
                    self.take_line()?;
                }
            }
            match status {
                TINFLStatus::NeedsMoreInput => break,
                // The window was full.
                TINFLStatus::HasMoreOutput => {}
                _ if self.has(Animation::Review) => {}
                _ => return None,
            }
        }
        Some(())
    }
    fn take_line(&mut self) -> Option<()> {
        let filter = self.line[0];
        if filter > 4 {
            return None;
        }
        // The first column has nothing at its left. The server uses no filters today.
        self.above[0] = 0;
        self.line[0] = 0;
        for x in 1..if filter > 0 { self.line.len() } else { 0 } {
            let guess = predict(filter, self.line[x - 1], self.above[x], self.above[x - 1]);
            self.line[x] = self.line[x].wrapping_add(guess);
        }
        let animation = Animation::ALL[self.lines / PET_FRAME.1];
        let y = self.lines % PET_FRAME.1;
        let pixels = &mut self.picture.pixels;
        let first = frames_before(animation as usize) * PET_FRAME.0 * PET_FRAME.1;
        if y == 0 {
            // `new` has reserved the memory.
            pixels.resize(first + animation.frames() * PET_FRAME.0 * PET_FRAME.1, 0);
        }
        let frames = pixels[first..].chunks_exact_mut(PET_FRAME.0 * PET_FRAME.1);
        for (frame, new) in frames.zip(self.line[1..].chunks_exact(PET_FRAME.0)) {
            frame[y * PET_FRAME.0..][..PET_FRAME.0].copy_from_slice(new);
        }
        self.lines += 1;
        core::mem::swap(&mut self.line, &mut self.above);
        self.line.clear();
        Some(())
    }
    /// This animation and all before it are there.
    pub fn has(&self, animation: Animation) -> bool {
        self.lines >= (animation as usize + 1) * PET_FRAME.1
    }
    /// A copy of the first animation, to look at while the rest arrives. `None` without memory.
    pub fn preview(&self) -> Option<PetPicture> {
        let (size, mut pixels) = (Animation::Idle.frames() * PET_FRAME.0 * PET_FRAME.1, Vec::new());
        pixels.try_reserve_exact(size).ok()?;
        pixels.extend_from_slice(&self.picture.pixels[..size]);
        Some(PetPicture { colors: self.picture.colors.clone(), pixels })
    }
    /// `None` if something is missing.
    pub fn finish(self) -> Option<PetPicture> {
        self.has(Animation::Review).then_some(self.picture)
    }
}
/// What a filter of PNG adds to a pixel, from the ones at the left, above, and above at the left.
fn predict(filter: u8, left: u8, up: u8, corner: u8) -> u8 {
    let (a, b, c) = (i16::from(left), i16::from(up), i16::from(corner));
    match filter {
        0 => 0,
        1 => left,
        2 => up,
        3 => ((a + b) / 2) as u8,
        _ => {
            let (to_left, to_up, to_corner) = ((b - c).abs(), (a - c).abs(), (a + b - 2 * c).abs());
            if to_left <= to_up && to_left <= to_corner {
                left
            } else if to_up <= to_corner {
                up
            } else {
                corner
            }
        }
    }
}

/// A file as from the server, with all filters. `color` gives the number of the color for an animation and a column, and
/// the red of a color is its number.
#[cfg(not(target_os = "none"))]
#[doc(hidden)]
pub fn test_file(color: impl Fn(usize, usize) -> u8) -> Vec<u8> {
    let pixel = |x: usize, y: usize| match (x.checked_sub(1), y.checked_sub(1)) {
        (Some(x), Some(y)) => color(y / PET_FRAME.1, x / PET_FRAME.0),
        _ => 0,
    };
    let mut lines = Vec::new();
    // Two more rows, as in newer sheets.
    for y in 1..=(Animation::ALL.len() + 2) * PET_FRAME.1 {
        let filter = (y % 5) as u8;
        lines.push(filter);
        lines.extend(
            (1..=LINE).map(|x| {
                pixel(x, y).wrapping_sub(predict(filter, pixel(x - 1, y), pixel(x, y - 1), pixel(x - 1, y - 1)))
            }),
        );
    }
    let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |kind: &[u8], data: &[u8]| {
        file.extend((data.len() as u32).to_be_bytes());
        // Nobody reads the checksum.
        file.extend([kind, data, &[0; 4]].concat());
    };
    let size = [LINE, lines.len() / (1 + LINE)].map(|size| (size as u32).to_be_bytes()).concat();
    chunk(b"IHDR", &[&size[..], &[8, 3, 0, 0, 0]].concat());
    chunk(b"PLTE", &(0..=255).flat_map(|red| [red, 200, 0]).collect::<Vec<u8>>());
    chunk(b"tRNS", &[&[255; 254][..], &[51, 0]].concat());
    for part in miniz_oxide::deflate::compress_to_vec_zlib(&lines, 1).chunks(1000) {
        chunk(b"IDAT", part);
    }
    chunk(b"IEND", &[]);
    file
}
