//! What goes over the connection between the simulated remote and its window: lines of text to the remote
//! (see `commands.rs`), and pictures back.
use std::io::{self, Read, Write};

/// Exit code of a remote that restarts.
pub const RESTART: i32 = 3;
/// Exit code of a remote that went into deep sleep.
pub const ASLEEP: i32 = 4;

/// Pixels as the panel has them: 5 bits red, 6 green, 5 blue.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Picture {
    pub width: u16,
    pub height: u16,
    /// The panel is on. If not, it shows black.
    pub on: bool,
    pub pixels: Vec<u16>,
}
const MAGIC: [u8; 4] = *b"PMpx";

impl Picture {
    pub fn write(&self, out: &mut impl Write) -> io::Result<()> {
        let mut bytes = Vec::with_capacity(9 + 2 * self.pixels.len());
        bytes.extend(MAGIC);
        bytes.extend(self.width.to_le_bytes());
        bytes.extend(self.height.to_le_bytes());
        bytes.push(self.on as u8);
        bytes.extend(self.pixels.iter().flat_map(|p| p.to_le_bytes()));
        out.write_all(&bytes)
    }
    pub fn read(input: &mut impl Read) -> io::Result<Picture> {
        let mut head = [0; 9];
        input.read_exact(&mut head)?;
        if head[..4] != MAGIC {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let (width, height) = (u16::from_le_bytes([head[4], head[5]]), u16::from_le_bytes([head[6], head[7]]));
        let mut bytes = vec![0; width as usize * height as usize * 2];
        input.read_exact(&mut bytes)?;
        let pixels = bytes.chunks_exact(2).map(|p| u16::from_le_bytes([p[0], p[1]])).collect();
        Ok(Picture { width, height, on: head[8] != 0, pixels })
    }
    /// Red, green and blue bytes. The low bits repeat the high ones, so that white is 255.
    pub fn rgb(&self) -> Vec<u8> {
        let widen = |value: u16, bits: u32| (value << (8 - bits) | value >> (2 * bits - 8)) as u8;
        let color = |&p: &u16| [widen(p >> 11, 5), widen(p >> 5 & 0x3F, 6), widen(p & 0x1F, 5)];
        match self.on {
            true => self.pixels.iter().flat_map(color).collect(),
            false => vec![0; 3 * self.pixels.len()],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_survives_the_connection() {
        let picture = Picture { width: 2, height: 1, on: true, pixels: vec![0xF800, 0xFFFF] };
        let mut bytes = Vec::new();
        picture.write(&mut bytes).unwrap();
        assert_eq!(Picture::read(&mut &bytes[..]).unwrap(), picture);
        assert_eq!(picture.rgb(), [255, 0, 0, 255, 255, 255]);
        assert_eq!(Picture { on: false, ..picture }.rgb(), [0; 6]);
        bytes[0] = 0;
        assert!(Picture::read(&mut &bytes[..]).is_err());
    }
}
