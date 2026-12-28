//! Random numbers for TLS, from the hardware generator (`esp_fill_random`).
//!
//! The generator is only truly random while the radio runs. TLS needs a WiFi
//! connection, so it always does then.
pub fn fill(buf: &mut [u8]) {
    esp_hal::rng::Rng::new().read(buf);
}
