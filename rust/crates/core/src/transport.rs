//! What ESP-NOW and BLE packets have in common.
c_enum! { pub enum CommsType { Espnow = 0, Ble = 1, } }
pub const VESC_COMM_CUSTOM_APP_DATA: u8 = 36;
pub const PUBMOTE_MAGIC: u8 = 169;

fn header(kind: CommsType) -> &'static [u8] {
    match kind {
        CommsType::Ble => &[VESC_COMM_CUSTOM_APP_DATA, PUBMOTE_MAGIC],
        CommsType::Espnow => &[PUBMOTE_MAGIC],
    }
}
/// Transport headers + payload. Returns the length, or 0 if `out` is too small.
pub fn comms_write_headers(out: &mut [u8], data: &[u8], kind: CommsType) -> usize {
    let header = header(kind);
    let total = header.len() + data.len();
    let Some(out) = out.get_mut(..total) else { return 0 };
    let (start, rest) = out.split_at_mut(header.len());
    start.copy_from_slice(header);
    rest.copy_from_slice(data);
    total
}
/// The payload after the transport headers, or `None` if they are missing.
pub fn comms_strip_headers(data: &[u8], kind: CommsType) -> Option<&[u8]> {
    data.strip_prefix(header(kind))
}
