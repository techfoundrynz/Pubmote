//! Reads the touch controller and passes the contacts to the UI loop.
use crate::display::event_loop;
use core::ffi::CStr;
use embassy_futures::select::{Either, select};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel};
use pm_drivers::touch::{Contacts, Touch, TouchConfig};
use pm_hal::{
    Edge, EspErr, gpio,
    time::{delay_ticks, now_ms},
};

const TAG: &CStr = c"slint_platform";
/// Without a usable INT pin.
const POLL_MS: u32 = 30;
const POLL_DOWN_MS: u32 = 20;
/// How long to wait before a controller that did not answer is started again.
const RETRY_MS: u32 = 100;
/// Some controllers do not signal the release, so they are also read this often while a finger is down.
const RELEASE_MS: u32 = 30;
/// How often to look whether the controller still works while there is no finger.
const CHECK_MS: u32 = 2000;

/// Reports that the UI has not seen yet. When it is full, the controller is read later.
static CONTACTS: Channel<CriticalSectionRawMutex, Contacts, 8> = Channel::new();

/// The next report for the UI loop. While a finger is down, only the last of several moves counts, as if
/// the controller was read just now. A press or release is never left out.
pub(super) fn next_contacts(down: bool) -> Option<Contacts> {
    let mut contacts = CONTACTS.try_receive().ok()?;
    while down
        && !contacts.is_empty()
        && let Ok(next) = CONTACTS.try_peek()
        && !next.is_empty()
    {
        contacts = next;
        let _ = CONTACTS.try_receive();
    }
    if !CONTACTS.is_empty() {
        event_loop::wake();
    }
    Some(contacts)
}

/// The INT pin, if its interrupt works.
fn interrupt_pin(config: &TouchConfig) -> Option<i32> {
    let pin = config.interrupt?;
    match gpio::install_isr_service() {
        // Somebody else may have installed it before.
        Ok(()) | Err(EspErr::INVALID_STATE) => {
            pm_hal::logi!(TAG, "Touch interrupt enabled on GPIO {}", pin);
            Some(pin)
        }
        Err(_) => {
            pm_hal::loge!(c"TP", "GPIO ISR install failed");
            None
        }
    }
}
/// Starts the controller, however long that takes. An FT3168 without a reset pin may be asleep, also after a
/// restart of the remote. A touch or some seconds of trying wake it. Everything else works without it.
async fn start_touch(config: &TouchConfig) -> Touch {
    let mut failed = false;
    loop {
        if let Ok(touch) = Touch::start(config).await {
            if failed {
                pm_hal::logi!(TAG, "The touch controller answers now");
            }
            return touch;
        }
        if !failed {
            pm_hal::logw!(TAG, "The touch controller does not answer. Trying again until it does");
            failed = true;
        }
        delay_ticks(RETRY_MS).await;
    }
}
async fn check(touch: &mut Touch) {
    if touch.check().await {
        pm_hal::logw!(TAG, "The touch controller hung and was started again");
    }
}
/// Starts the controller and reads it for ever. Runs on `System`.
pub(super) async fn run_touch(config: &TouchConfig) {
    let mut touch = start_touch(config).await;
    let mut interrupt = interrupt_pin(config);
    let mut down = false;
    let mut checked = now_ms();
    loop {
        if let Some(pin) = interrupt {
            let edge = async {
                if gpio::wait_for_edge(pin, Edge::Falling).await.is_err() {
                    interrupt = None;
                }
            };
            let waited = select(edge, delay_ticks(if down { RELEASE_MS } else { CHECK_MS })).await;
            if !down && matches!(waited, Either::Second(())) {
                check(&mut touch).await;
                continue;
            }
        } else {
            delay_ticks(if down { POLL_DOWN_MS } else { POLL_MS }).await;
            if !down && now_ms() - checked >= CHECK_MS as i64 {
                checked = now_ms();
                check(&mut touch).await;
            }
        }
        let contacts = touch.read().await;
        if down || !contacts.is_empty() {
            CONTACTS.send(contacts).await;
            event_loop::wake();
        }
        down = !contacts.is_empty();
    }
}
#[cfg(not(target_os = "none"))]
pub mod fake {
    use super::*;
    pub fn reset() {
        CONTACTS.clear();
    }
    /// Runs the touch task of [`run_touch`] in a test.
    pub async fn touch_task(config: TouchConfig) {
        run_touch(&config).await;
    }
}
