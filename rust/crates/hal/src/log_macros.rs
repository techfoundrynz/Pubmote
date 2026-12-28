//! `ESP_LOGx` equivalents. The output line is the same as from C:
//! `I (1234) TAG: message`. The tag is a `&CStr`, e.g. `c"PUBREMOTE-IMU"`.
#[macro_export]
macro_rules! log_at {
    ($level:expr, $tag:expr, $($arg:tt)*) => {
        if $crate::log::enabled($level, $tag) {
            $crate::log::write($level, $tag, ::core::format_args!($($arg)*));
        }
    };
}
#[macro_export]
macro_rules! loge { ($tag:expr, $($arg:tt)*) => { $crate::log_at!($crate::log::Level::Error, $tag, $($arg)*) }; }
#[macro_export]
macro_rules! logw { ($tag:expr, $($arg:tt)*) => { $crate::log_at!($crate::log::Level::Warn, $tag, $($arg)*) }; }
#[macro_export]
macro_rules! logi { ($tag:expr, $($arg:tt)*) => { $crate::log_at!($crate::log::Level::Info, $tag, $($arg)*) }; }
#[macro_export]
macro_rules! logd { ($tag:expr, $($arg:tt)*) => { $crate::log_at!($crate::log::Level::Debug, $tag, $($arg)*) }; }
