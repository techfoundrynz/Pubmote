#![no_std]
#![no_main]
use pm_hal::{
    ConsolePort,
    boot::{Config, start},
};

esp_bootloader_esp_idf::esp_app_desc!();

#[esp_hal::main]
fn main() -> ! {
    // The Avaspark board has a UART bridge and quad PSRAM, which is not faster than flash.
    let small = pm_board::BOARD == "avaspark_esp32s3_touch_128";
    start(
        Config {
            log_port: if small { ConsolePort::Uart0 } else { ConsolePort::UsbSerialJtag },
            octal_psram: !small,
            code_in_psram: !small,
        },
        pm_app::boot::app_main,
    )
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    pm_hal::boot::panicked(info)
}
