//! Shared by both `lcd` backends.

/// Pins and clock of the panel bus.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Bus {
    pub clk: i32,
    pub cs: i32,
    pub wires: Wires,
    pub hz: u32,
}
/// How commands and pixels travel. Commands and parameters always use one data line.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Wires {
    /// Four wire SPI: `dc` is low for the 8-bit command and high for the data.
    Spi { mosi: i32, dc: i32 },
    /// QSPI: a 32-bit header `opcode, 0, command, 0`, then the data. Pixels use all four lines.
    Quad { data: [i32; 4] },
}
/// First header byte on the QSPI bus.
pub const OPCODE_WRITE: u8 = 0x02;
pub const OPCODE_READ: u8 = 0x03;
pub const OPCODE_COLOR: u8 = 0x32;
