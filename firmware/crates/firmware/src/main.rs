#![no_std]
#![no_main]
mod app_desc;
use pm_hal::{
    ConsolePort,
    boot::{Config, start},
};

#[esp_hal::main]
fn main() -> ! {
    start(
        Config {
            log_port: if pm_board::CONSOLE_UART { ConsolePort::Uart0 } else { ConsolePort::UsbSerialJtag },
            octal_psram: pm_board::PSRAM_OCTAL,
            psram_mhz: pm_board::PSRAM_MHZ as u8,
            code_in_psram: pm_board::CODE_IN_PSRAM,
        },
        pm_app::boot::app_main,
    )
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    pm_hal::boot::panicked(info)
}
