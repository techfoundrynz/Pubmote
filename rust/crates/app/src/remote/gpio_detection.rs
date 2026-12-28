//! Which ESP32-S3 pins can wake the remote from deep sleep.

pub fn gpio_supports_wakeup_from_deep_sleep(pin: i32) -> bool {
    match pin {
        -1 => false,
        19 | 20 => false,         // USB
        26..=32 => false,         // Flash and PSRAM
        0 | 3 | 45 | 46 => false, // Strapping pins; can be used with caution, but better to avoid
        _ => true,
    }
}
