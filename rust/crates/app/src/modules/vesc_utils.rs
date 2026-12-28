pub fn vesc_crc16(_buf: &[u8]) -> u16 { todo!() }
/// Wraps a payload into a VESC packet. Returns its length, or 0 if `out` is too small.
pub fn vesc_wrap_packet(_payload: &[u8], _out: &mut [u8]) -> usize { todo!() }
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VescParse {
    /// A valid packet.
    Packet { payload_len: usize, consumed: usize },
    /// More bytes are needed.
    Incomplete,
    /// Bad header, stop byte or checksum.
    Invalid { consumed: usize },
    /// `out` is too small.
    TooSmall { consumed: usize },
}
pub fn vesc_parse_packet(_stream: &[u8], _out: &mut [u8]) -> VescParse { todo!() }
