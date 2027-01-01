//! Brightness, high brightness mode and sleep of the panel.
//!
//! Any task may ask for them. The UI loop owns the panel and does it between two frames, because a
//! command in the middle of a frame would disturb the pixel transfers.
use crate::display::event_loop;
use core::{
    ffi::CStr,
    sync::atomic::{AtomicBool, AtomicU8, Ordering::SeqCst},
};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use embassy_time::{Duration, with_timeout};
use pm_drivers::panel::{LcdPanel, PANEL};

const TAG: &CStr = c"PUBMOTE-PANEL";
/// Longest wait for the panel.
const OFF_TIMEOUT: Duration = Duration::from_secs(1);

static INITIALIZED: AtomicBool = AtomicBool::new(false);
static BL_LEVEL: AtomicU8 = AtomicU8::new(0);
static HBM_ACTIVE: AtomicBool = AtomicBool::new(false);

/// What the panel does not know yet, as bits. The values are in the statics above, so only the latest
/// ones are sent.
static REQUESTS: AtomicU8 = AtomicU8::new(0);
const BRIGHTNESS: u8 = 1;
const HBM: u8 = 2;
const OFF: u8 = 4;
static OFF_DONE: Signal<CriticalSectionRawMutex, ()> = Signal::new();

fn request(what: u8) {
    REQUESTS.fetch_or(what, SeqCst);
    event_loop::wake();
}
/// What other tasks have asked for, with the values of that moment.
#[derive(Clone, Copy)]
pub(super) struct Requests {
    hbm: Option<bool>,
    brightness: Option<u8>,
    off: bool,
}
/// `None` if nothing is new.
pub(super) fn take_requests() -> Option<Requests> {
    let requests = REQUESTS.swap(0, SeqCst);
    let hbm = display_get_hbm();
    let level = if hbm { 0 } else { display_get_bl_level() };
    (requests != 0).then(|| Requests {
        hbm: (requests & HBM != 0).then_some(hbm),
        brightness: (requests & (HBM | BRIGHTNESS) != 0).then_some(level),
        off: requests & OFF != 0,
    })
}
/// Sends them. Only between two frames.
pub(super) fn apply(panel: &mut LcdPanel, requests: Requests) {
    if let Some(on) = requests.hbm {
        panel.set_hbm(on);
    }
    if let Some(level) = requests.brightness {
        panel.set_brightness(level);
    }
    if requests.off {
        let _ = panel.disp_on_off(false);
        panel.sleep();
        OFF_DONE.signal(());
    }
}

pub fn panel_is_initialized() -> bool {
    INITIALIZED.load(SeqCst)
}
/// The panel runs. Until then, brightness changes are ignored.
pub(super) fn set_initialized() {
    INITIALIZED.store(true, SeqCst);
}
pub fn display_get_bl_level() -> u8 {
    BL_LEVEL.load(SeqCst)
}
pub fn display_get_hbm() -> bool {
    HBM_ACTIVE.load(SeqCst)
}
pub fn display_supports_hbm() -> bool {
    PANEL.supports_hbm()
}
pub fn display_set_hbm(active: bool) {
    if active && !display_supports_hbm() {
        return;
    }
    HBM_ACTIVE.store(active, SeqCst);
    if panel_is_initialized() {
        request(HBM);
    }
}
pub fn display_set_bl_level(level: u8) {
    let initialized = panel_is_initialized();
    pm_hal::logi!(TAG, "display_set_bl_level: {} (is_initialized: {})", level, initialized as i32);
    if initialized {
        BL_LEVEL.store(level, SeqCst);
        if !display_get_hbm() {
            request(BRIGHTNESS);
        }
    }
}
/// Turns the panel off before a deep sleep. Never on the UI task.
pub async fn display_off() {
    pm_hal::logi!(TAG, "Display sleep");
    if !panel_is_initialized() {
        return;
    }
    OFF_DONE.reset();
    request(OFF);
    if with_timeout(OFF_TIMEOUT, OFF_DONE.wait()).await.is_err() {
        pm_hal::logw!(TAG, "panel IO lock timed out; skipping panel access");
    }
    if pm_drivers::touch::TOUCH.is_some() {
        // No touch driver implements sleep. The error is expected.
        pm_hal::loge!(c"TP", "Sleep mode not supported!");
    }
}
#[cfg(not(target_os = "none"))]
pub mod fake {
    use super::*;
    /// Forgets the panel of the last test.
    pub fn reset() {
        INITIALIZED.store(false, SeqCst);
        BL_LEVEL.store(0, SeqCst);
        HBM_ACTIVE.store(false, SeqCst);
        REQUESTS.store(0, SeqCst);
    }
}
