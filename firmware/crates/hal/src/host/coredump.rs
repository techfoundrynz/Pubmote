//! The core dump partition.
use crate::{CoredumpSummary, EspErr, EspResult};
use std::sync::Mutex;

static IMAGE: Mutex<EspResult<CoredumpSummary>> = Mutex::new(Err(EspErr::NOT_FOUND));

/// `NOT_FOUND`: no dump. `INVALID_SIZE` or `INVALID_CRC`: a damaged one.
pub fn image_check() -> EspResult {
    IMAGE.lock().unwrap().as_ref().map(|_| ()).map_err(|e| *e)
}
/// The start has ended well.
pub fn start_done() {}
pub fn image_erase() -> EspResult {
    *IMAGE.lock().unwrap() = Err(EspErr::NOT_FOUND);
    Ok(())
}
pub fn get_summary() -> EspResult<CoredumpSummary> {
    IMAGE.lock().unwrap().clone()
}

pub mod fake {
    use super::*;
    pub fn reset() {
        set_image(Err(EspErr::NOT_FOUND));
    }
    pub fn set_image(image: EspResult<CoredumpSummary>) {
        *IMAGE.lock().unwrap() = image;
    }
}
