//! Packet framing of the VESC serial and BLE protocol.
pub fn vesc_crc16(buf: &[u8]) -> u16 {
    let mut crc = 0u16;
    for byte in buf {
        crc ^= (*byte as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 { (crc << 1) ^ 0x1021 } else { crc << 1 };
        }
    }
    crc
}
/// Wraps a payload into a VESC packet. Returns its length, or 0 if the payload
/// is empty or `out` is too small.
pub fn vesc_wrap_packet(payload: &[u8], out: &mut [u8]) -> usize {
    let len = payload.len();
    if len == 0 {
        return 0;
    }
    let header = if len <= 255 { 2 } else { 3 };
    let total = header + len + 3;
    if total > out.len() {
        return 0;
    }
    if header == 2 {
        out[..2].copy_from_slice(&[2, len as u8]);
    } else {
        out[..3].copy_from_slice(&[3, (len >> 8) as u8, len as u8]);
    }
    out[header..header + len].copy_from_slice(payload);
    let crc = vesc_crc16(payload).to_be_bytes();
    out[header + len..total].copy_from_slice(&[crc[0], crc[1], 3]);
    total
}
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
/// Parses the packet at the start of `stream` and copies its payload to `out`.
pub fn vesc_parse_packet(stream: &[u8], out: &mut [u8]) -> VescParse {
    // The first byte is the number of length bytes plus one.
    let header = match stream.first() {
        None => return VescParse::Incomplete,
        Some(start @ 2..=4) => *start as usize,
        Some(_) => return VescParse::Invalid { consumed: 1 },
    };
    if stream.len() < header {
        return VescParse::Incomplete;
    }
    let payload_len = stream[1..header].iter().fold(0, |len, byte| len << 8 | *byte as usize);
    if payload_len > out.len() {
        return VescParse::TooSmall { consumed: 1 };
    }
    let total = header + payload_len + 3;
    if stream.len() < total {
        return VescParse::Incomplete;
    }
    let (payload, end) = stream[header..total].split_at(payload_len);
    if end[2] != 3 || u16::from_be_bytes([end[0], end[1]]) != vesc_crc16(payload) {
        return VescParse::Invalid { consumed: 1 };
    }
    out[..payload_len].copy_from_slice(payload);
    VescParse::Packet { payload_len, consumed: total }
}
