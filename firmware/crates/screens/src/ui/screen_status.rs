//! Cached navigation state; safe to query from any task.
use core::sync::atomic::{AtomicU8, Ordering::SeqCst};
use pm_control::{
    bms::bms_set_reads, lights::lights_set_read_interval, lock::lock_set_read_interval,
    pairing::pairing_set_screen_open,
};
use pm_ui::Screen;

static CACHED_ACTIVE_SCREEN: AtomicU8 = AtomicU8::new(Screen::Splash as u8);

fn is(screen: Screen) -> bool {
    CACHED_ACTIVE_SCREEN.load(SeqCst) == screen as u8
}
/// The screen that the navigation last switched to.
pub fn cached_active_screen() -> Screen {
    let raw = CACHED_ACTIVE_SCREEN.load(SeqCst);
    ALL_SCREENS.into_iter().find(|s| *s as u8 == raw).unwrap_or(Screen::Splash)
}
pub(crate) fn set_cached_active_screen(screen: Screen) {
    CACHED_ACTIVE_SCREEN.store(screen as u8, SeqCst);
    pairing_set_screen_open(screen == Screen::Pairing);
    lights_set_read_interval(match screen {
        Screen::Stats => 5000,
        Screen::BoardLights => 1000,
        _ => 0,
    });
    lock_set_read_interval(match screen {
        Screen::Stats => 5000,
        Screen::Menu => 1000,
        _ => 0,
    });
    match screen {
        Screen::Stats => bms_set_reads(5000, false),
        Screen::Bms => bms_set_reads(1000, true),
        _ => bms_set_reads(0, false),
    }
}
/// Every screen, in the order of the `.slint` enum.
pub const ALL_SCREENS: [Screen; 27] = [
    Screen::Splash,
    Screen::Stats,
    Screen::Menu,
    Screen::Settings,
    Screen::Pairing,
    Screen::InputCalibration,
    Screen::About,
    Screen::Update,
    Screen::Wifi,
    Screen::Charge,
    Screen::Motion,
    Screen::Boards,
    Screen::Games,
    Screen::Game,
    Screen::Extras,
    Screen::DisplayTest,
    Screen::BoardLights,
    Screen::Bms,
    Screen::Inputs,
    Screen::StickCurve,
    Screen::Button,
    Screen::ButtonAction,
    Screen::MotionDetails,
    Screen::Display,
    Screen::ThemeColor,
    Screen::Sound,
    Screen::Choice,
];
pub fn is_about_screen_active() -> bool {
    is(Screen::About)
}
pub fn is_charge_screen_active() -> bool {
    is(Screen::Charge)
}
/// The Motion page or its details.
pub fn is_motion_screen_active() -> bool {
    is(Screen::Motion) || is(Screen::MotionDetails)
}
pub fn is_input_calibration_screen_active() -> bool {
    is(Screen::InputCalibration)
}
pub fn is_stick_curve_screen_active() -> bool {
    is(Screen::StickCurve)
}
pub fn is_pairing_screen_active() -> bool {
    is(Screen::Pairing)
}
pub fn is_splash_screen_active() -> bool {
    is(Screen::Splash)
}
pub fn is_stats_screen_active() -> bool {
    is(Screen::Stats)
}
pub fn is_update_screen_active() -> bool {
    is(Screen::Update)
}
