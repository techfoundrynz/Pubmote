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
    NVS_INVALID_HANDLE = 0x1107, "ESP_ERR_NVS_INVALID_HANDLE";
    NVS_REMOVE_FAILED = 0x1108, "ESP_ERR_NVS_REMOVE_FAILED";
    NVS_KEY_TOO_LONG = 0x1109, "ESP_ERR_NVS_KEY_TOO_LONG";
    NVS_PAGE_FULL = 0x110A, "ESP_ERR_NVS_PAGE_FULL";
    NVS_INVALID_STATE = 0x110B, "ESP_ERR_NVS_INVALID_STATE";
    NVS_INVALID_LENGTH = 0x110C, "ESP_ERR_NVS_INVALID_LENGTH";
    NVS_NO_FREE_PAGES = 0x110D, "ESP_ERR_NVS_NO_FREE_PAGES";
    NVS_VALUE_TOO_LONG = 0x110E, "ESP_ERR_NVS_VALUE_TOO_LONG";
    NVS_PART_NOT_FOUND = 0x110F, "ESP_ERR_NVS_PART_NOT_FOUND";
    NVS_NEW_VERSION_FOUND = 0x1110, "ESP_ERR_NVS_NEW_VERSION_FOUND";
    NVS_CONTENT_DIFFERS = 0x1118, "ESP_ERR_NVS_CONTENT_DIFFERS";
    OTA_VALIDATE_FAILED = 0x1503, "ESP_ERR_OTA_VALIDATE_FAILED";
    FLASH_OP_FAIL = 0x6001, "ESP_ERR_FLASH_OP_FAIL";
    FLASH_OP_TIMEOUT = 0x6002, "ESP_ERR_FLASH_OP_TIMEOUT";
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
