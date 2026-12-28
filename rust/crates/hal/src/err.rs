use core::fmt;

/// An `esp_err_t` other than `ESP_OK`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct EspErr(pub i32);
pub type EspResult<T = ()> = Result<T, EspErr>;

macro_rules! errors {
    ($($name:ident = $value:expr, $text:literal;)*) => {
        impl EspErr {
            $(pub const $name: EspErr = EspErr($value);)*
            /// Same text as `esp_err_to_name`.
            pub fn name(self) -> &'static str {
                match self.0 {
                    0 => "ESP_OK",
                    $($value => $text,)*
                    _ => "UNKNOWN ERROR",
                }
            }
        }
    };
}
errors! {
    FAIL = -1, "ESP_FAIL";
    NO_MEM = 0x101, "ESP_ERR_NO_MEM";
    INVALID_ARG = 0x102, "ESP_ERR_INVALID_ARG";
    INVALID_STATE = 0x103, "ESP_ERR_INVALID_STATE";
    INVALID_SIZE = 0x104, "ESP_ERR_INVALID_SIZE";
    NOT_FOUND = 0x105, "ESP_ERR_NOT_FOUND";
    NOT_SUPPORTED = 0x106, "ESP_ERR_NOT_SUPPORTED";
    TIMEOUT = 0x107, "ESP_ERR_TIMEOUT";
    INVALID_RESPONSE = 0x108, "ESP_ERR_INVALID_RESPONSE";
    INVALID_CRC = 0x109, "ESP_ERR_INVALID_CRC";
    INVALID_VERSION = 0x10A, "ESP_ERR_INVALID_VERSION";
    NOT_FINISHED = 0x10C, "ESP_ERR_NOT_FINISHED";
    NVS_NOT_INITIALIZED = 0x1101, "ESP_ERR_NVS_NOT_INITIALIZED";
    NVS_NOT_FOUND = 0x1102, "ESP_ERR_NVS_NOT_FOUND";
    NVS_TYPE_MISMATCH = 0x1103, "ESP_ERR_NVS_TYPE_MISMATCH";
    NVS_READ_ONLY = 0x1104, "ESP_ERR_NVS_READ_ONLY";
    NVS_NOT_ENOUGH_SPACE = 0x1105, "ESP_ERR_NVS_NOT_ENOUGH_SPACE";
    NVS_INVALID_NAME = 0x1106, "ESP_ERR_NVS_INVALID_NAME";
    NVS_INVALID_LENGTH = 0x110C, "ESP_ERR_NVS_INVALID_LENGTH";
    NVS_NO_FREE_PAGES = 0x110D, "ESP_ERR_NVS_NO_FREE_PAGES";
    NVS_NEW_VERSION_FOUND = 0x1110, "ESP_ERR_NVS_NEW_VERSION_FOUND";
    WIFI_NOT_INIT = 0x3001, "ESP_ERR_WIFI_NOT_INIT";
    WIFI_NOT_STARTED = 0x3002, "ESP_ERR_WIFI_NOT_STARTED";
    WIFI_NOT_STOPPED = 0x3003, "ESP_ERR_WIFI_NOT_STOPPED";
    WIFI_IF = 0x3004, "ESP_ERR_WIFI_IF";
    WIFI_MODE = 0x3005, "ESP_ERR_WIFI_MODE";
    WIFI_STATE = 0x3006, "ESP_ERR_WIFI_STATE";
    WIFI_CONN = 0x3007, "ESP_ERR_WIFI_CONN";
    WIFI_NVS = 0x3008, "ESP_ERR_WIFI_NVS";
    WIFI_MAC = 0x3009, "ESP_ERR_WIFI_MAC";
    WIFI_SSID = 0x300a, "ESP_ERR_WIFI_SSID";
    WIFI_PASSWORD = 0x300b, "ESP_ERR_WIFI_PASSWORD";
    WIFI_TIMEOUT = 0x300c, "ESP_ERR_WIFI_TIMEOUT";
    WIFI_WAKE_FAIL = 0x300d, "ESP_ERR_WIFI_WAKE_FAIL";
    WIFI_WOULD_BLOCK = 0x300e, "ESP_ERR_WIFI_WOULD_BLOCK";
    WIFI_NOT_CONNECT = 0x300f, "ESP_ERR_WIFI_NOT_CONNECT";
    WIFI_POST = 0x3012, "ESP_ERR_WIFI_POST";
    WIFI_INIT_STATE = 0x3013, "ESP_ERR_WIFI_INIT_STATE";
    WIFI_STOP_STATE = 0x3014, "ESP_ERR_WIFI_STOP_STATE";
    WIFI_NOT_ASSOC = 0x3015, "ESP_ERR_WIFI_NOT_ASSOC";
    WIFI_TX_DISALLOW = 0x3016, "ESP_ERR_WIFI_TX_DISALLOW";
    ESPNOW_NOT_INIT = 0x3065, "ESP_ERR_ESPNOW_NOT_INIT";
    ESPNOW_ARG = 0x3066, "ESP_ERR_ESPNOW_ARG";
    ESPNOW_NO_MEM = 0x3067, "ESP_ERR_ESPNOW_NO_MEM";
    ESPNOW_FULL = 0x3068, "ESP_ERR_ESPNOW_FULL";
    ESPNOW_NOT_FOUND = 0x3069, "ESP_ERR_ESPNOW_NOT_FOUND";
    ESPNOW_INTERNAL = 0x306a, "ESP_ERR_ESPNOW_INTERNAL";
    ESPNOW_EXIST = 0x306b, "ESP_ERR_ESPNOW_EXIST";
    ESPNOW_IF = 0x306c, "ESP_ERR_ESPNOW_IF";
    ESPNOW_CHAN = 0x306d, "ESP_ERR_ESPNOW_CHAN";
    OTA_PARTITION_CONFLICT = 0x1501, "ESP_ERR_OTA_PARTITION_CONFLICT";
    OTA_SELECT_INFO_INVALID = 0x1502, "ESP_ERR_OTA_SELECT_INFO_INVALID";
    OTA_VALIDATE_FAILED = 0x1503, "ESP_ERR_OTA_VALIDATE_FAILED";
    IMAGE_FLASH_FAIL = 0x2001, "ESP_ERR_IMAGE_FLASH_FAIL";
    IMAGE_INVALID = 0x2002, "ESP_ERR_IMAGE_INVALID";
    HTTP_MAX_REDIRECT = 0x7001, "ESP_ERR_HTTP_MAX_REDIRECT";
    HTTP_CONNECT = 0x7002, "ESP_ERR_HTTP_CONNECT";
    HTTP_WRITE_DATA = 0x7003, "ESP_ERR_HTTP_WRITE_DATA";
    HTTP_FETCH_HEADER = 0x7004, "ESP_ERR_HTTP_FETCH_HEADER";
    HTTP_INVALID_TRANSPORT = 0x7005, "ESP_ERR_HTTP_INVALID_TRANSPORT";
    HTTP_CONNECTING = 0x7006, "ESP_ERR_HTTP_CONNECTING";
    HTTP_EAGAIN = 0x7007, "ESP_ERR_HTTP_EAGAIN";
    HTTP_CONNECTION_CLOSED = 0x7008, "ESP_ERR_HTTP_CONNECTION_CLOSED";
    HTTP_READ_TIMEOUT = 0x700b, "ESP_ERR_HTTP_READ_TIMEOUT";
    HTTP_INCOMPLETE_DATA = 0x700c, "ESP_ERR_HTTP_INCOMPLETE_DATA";
    HTTP_REDIRECT_DOWNGRADE = 0x700d, "ESP_ERR_HTTP_REDIRECT_DOWNGRADE";
}

impl EspErr {
    /// Turns an `esp_err_t` into a `Result`.
    pub fn check(code: i32) -> EspResult {
        if code == 0 { Ok(()) } else { Err(EspErr(code)) }
    }
}
impl fmt::Debug for EspErr {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} ({:#x})", self.name(), self.0)
    }
}
impl fmt::Display for EspErr {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// `esp_err_t` value of a result, for code and output that needs the number.
pub trait Code {
    fn code(&self) -> i32;
}
impl<T> Code for EspResult<T> {
    fn code(&self) -> i32 {
        self.as_ref().err().map_or(0, |e| e.0)
    }
}
