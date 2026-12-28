//! The display test page, for a caller on another task.
use crate::screens::ui_access::on_ui;
use alloc::string::String;
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use embassy_time::{Duration, with_timeout};
use pm_hal::sync::Critical;
use pm_ui::{Screen, UiState, slint::ComponentHandle};

static BEFORE: Critical<Screen> = Critical::new(Screen::Menu);

/// Shows the page. It changes its colour by itself.
pub fn display_test_open() {
    on_ui(|ui| {
        let state = ui.global::<UiState>();
        BEFORE.set(state.get_screen());
        state.set_screen(Screen::DisplayTest);
    });
}
/// Goes back to the page that was open before.
pub fn display_test_close() {
    on_ui(|ui| ui.global::<UiState>().set_screen(BEFORE.get()));
}
/// What the page says about the last touch, one line for each finger. `None` before the first one.
pub async fn display_test_touches() -> Option<String> {
    static ANSWER: Signal<CriticalSectionRawMutex, Option<String>> = Signal::new();
    ANSWER.reset();
    on_ui(|ui| {
        let state = ui.global::<UiState>();
        ANSWER.signal(state.get_display_test_hardware_input().then(|| state.get_display_test_coordinates().into()));
    });
    with_timeout(Duration::from_secs(1), ANSWER.wait()).await.ok().flatten()
}
