//! The Arcade page: the list of the installed games.
use crate::screens::{game_screen::game_refresh_catalog, ui_access::open_screen};
use pm_core::haptic::HapticFeedbackPattern;
use pm_services::haptic::haptic_vibrate;
use pm_ui::Screen;

pub fn handle_open_games() {
    haptic_vibrate(HapticFeedbackPattern::DoubleClick);
    open_screen(Screen::Games);
}

pub fn handle_games_back() {
    open_screen(Screen::Extras);
}

pub fn setup_games_properties() {
    game_refresh_catalog();
}
