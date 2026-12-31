//! The BMS of the board. The transmitter asks for its values when it has nothing else to send.
use pm_core::{
    control::bms::{Bms, BmsView},
    protocol::*,
};
use pm_hal::{sync::Critical, time::now_ms};
use pm_settings::state::settings_get_pairing;

static BMS: Critical<Bms> = Critical::new(Bms::new());

/// For another page. 0 stops reading.
pub fn bms_set_reads(ms: i64, with_cells: bool) {
    BMS.with(|bms| bms.set_reads(ms, with_cells));
}
/// The board has a BMS with fresh values.
pub fn bms_available() -> bool {
    BMS.with(|bms| bms.available())
}
pub fn bms_view() -> Option<BmsView> {
    BMS.with(|bms| bms.view(now_ms()))
}
pub(crate) fn bms_link_lost() {
    BMS.with(Bms::link_lost);
}
pub(crate) fn bms_next(now: i64, secret: u32) -> Option<[u8; PROTOCOL_BMS_REQUEST_BYTES]> {
    BMS.with(|bms| bms.next(now)).map(|from| protocol_encode_bms_request(secret, from))
}
pub(crate) fn bms_summary_received(data: &[u8]) {
    if let Some(summary) = protocol_decode_bms(data, settings_get_pairing().secret_code) {
        BMS.with(|bms| bms.summary_received(now_ms(), summary));
    }
}
pub(crate) fn bms_cells_received(data: &[u8]) {
    if let Some((from, cells)) = protocol_decode_bms_cells(data, settings_get_pairing().secret_code) {
        BMS.with(|bms| bms.cells_received(from, cells));
    }
}
