//! Short forms for the way every screen reaches the UI.
use crate::{display::event_loop::invoke_from_event_loop, ui::slint_window::get_slint_window};
use pm_ui::{AppWindow, Screen, UiState, slint::ComponentHandle};

/// Runs `f` with `UiState`. UI task only; `None` without a window.
pub fn global<R>(f: impl FnOnce(UiState) -> R) -> Option<R> {
    get_slint_window().map(|ui| f(ui.global()))
}
/// Runs `f` on the UI task, after the current event.
pub fn on_ui(f: impl FnOnce(&AppWindow) + Send + 'static) {
    invoke_from_event_loop(move || {
        if let Some(ui) = get_slint_window() {
            f(&ui);
        }
    });
}
/// Changes the screen from the event loop.
pub fn open_screen(screen: Screen) {
    on_ui(move |ui| ui.global::<UiState>().set_screen(screen));
}
/// Changes the screen now. UI task only.
pub fn set_screen(screen: Screen) {
    global(|state| state.set_screen(screen));
}
/// A question with "Cancel" and `confirm`, which closes the dialog and runs `accepted`. UI task only.
pub fn ask(title: &str, message: &str, confirm: &str, accepted: impl Fn() + 'static) {
    let close = || global(|state| state.set_show_confirm_dialog(false));
    global(|state| {
        state.on_confirm_dialog_accepted(move || {
            close();
            accepted();
        });
        state.on_confirm_dialog_rejected(move || _ = close());
        state.set_confirm_dialog_title(title.into());
        state.set_confirm_dialog_message(message.into());
        state.set_confirm_dialog_confirm_text(confirm.into());
        state.set_confirm_dialog_cancel_text("Cancel".into());
        state.set_confirm_dialog_cancel_variant("secondary".into());
        state.set_confirm_dialog_variant("standard".into());
        state.set_show_confirm_dialog(true);
    });
}

const SCREENS: [Screen; 27] = [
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
/// The screen that `screen as i32` came from.
pub fn screen_from_raw(raw: i32) -> Option<Screen> {
    SCREENS.into_iter().find(|s| *s as i32 == raw)
}
