//! The core dump partition. Nothing writes dumps yet, so there never is one.
use crate::{CoredumpSummary, EspErr, EspResult};

/// `NOT_FOUND`: no dump. `INVALID_SIZE` or `INVALID_CRC`: a damaged one.
pub fn image_check() -> EspResult {
    Err(EspErr::NOT_FOUND)
}
pub fn image_erase() -> EspResult {
    Err(EspErr::NOT_FOUND)
}
pub fn get_summary() -> EspResult<CoredumpSummary> {
    Err(EspErr::NOT_FOUND)
}
