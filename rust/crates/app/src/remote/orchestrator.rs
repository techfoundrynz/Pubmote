//! Starts the USB console once the splash screen is gone, then polls it.
use crate::{
    remote::console::{console_init, console_poll_usb},
    ui::screen_status::is_splash_screen_active,
};
use pm_hal::task::{self, PsramStack, TaskConfig};

const ORCHESTRATOR_PERIOD_MS: u32 = 250;

fn orchestrator_task() {
    // Terminal probing may wait for a host response; leave the splash first.
    while is_splash_screen_active() {
        task::delay_ms(20);
    }
    console_init();
    loop {
        console_poll_usb();
        task::delay_ms(ORCHESTRATOR_PERIOD_MS);
    }
}

pub fn orchestrator_init() {
    static STACK: PsramStack = PsramStack::new();
    let config = TaskConfig { name: c"orchestrator", stack: 4096, priority: 1, core: None };
    // The remote works without a console.
    let _ = STACK.spawn(config, orchestrator_task);
}
