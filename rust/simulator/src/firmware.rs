//! Starts the firmware and reaches into it where the controls need more than hardware.
use crate::receiver::Mac;
use pm_app::{
    display::event_loop::invoke_from_event_loop,
    modules::{
        settings_state::{settings_get_calibration, settings_get_pairing, settings_get_pins, settings_publish_pairing},
        settings_types::{CalibrationSettings, PairedDevice, PairingSettings},
    },
    remote::{
        input_settings::settings_store_input_state,
        settings::{save_pairing_data, settings_flush, settings_init},
    },
    ui::slint_window::get_slint_window,
};
use pm_hal::EspResult;
use pm_ui::{Screen, UiState, slint::ComponentHandle};

/// The task that ESP-IDF calls `main`. It starts all others and ends.
pub fn start() {
    // It has 8 KB on the device. A debug build on a computer needs far more.
    let main = std::thread::Builder::new().name("main".into()).stack_size(16 << 20);
    main.spawn(pm_app::boot::app_main).expect("no thread for the firmware");
}
/// Saves the settings of a remote that is calibrated and paired with this board. Call it before [`start`].
pub fn prepare(mac: Mac, channel: u8, secret: u32, vehicle: u8) -> EspResult {
    settings_init()?;
    let full = CalibrationSettings { x_min: 1, x_max: 4095, x_center: 2048, y_min: 1, y_max: 4095, y_center: 2048, ..settings_get_calibration() };
    settings_store_input_state(&settings_get_pins(), &full)?;
    let mut devices = settings_get_pairing().devices;
    devices[0] = PairedDevice { mac, channel, secret_code: secret, vehicle_type: vehicle };
    settings_publish_pairing(&PairingSettings { secret_code: secret, remote_addr: mac, channel, devices, device_count: 1, default_index: 0 });
    save_pairing_data();
    pm_hal::exec::block_on(settings_flush());
    Ok(())
}
/// The names in the controls window.
fn screen(name: &str) -> Option<Screen> {
    Some(match name {
        "stats" => Screen::Stats,
        "menu" => Screen::Menu,
        "settings" => Screen::Settings,
        "boards" => Screen::Boards,
        "pairing" => Screen::Pairing,
        "wifi" => Screen::Wifi,
        "input-calibration" => Screen::InputCalibration,
        "imu-calibration" => Screen::ImuCalibration,
        "about" => Screen::About,
        "update" => Screen::Update,
        "charge" => Screen::Charge,
        "extras" => Screen::Extras,
        "display-test" => Screen::DisplayTest,
        "games" => Screen::Games,
        _ => return None,
    })
}
/// Goes to a screen as the UI itself does. False if there is no such screen.
pub fn show_screen(name: &str) -> bool {
    let Some(screen) = screen(name) else { return false };
    invoke_from_event_loop(move || {
        if let Some(window) = get_slint_window() {
            window.global::<UiState>().set_screen(screen);
        }
    });
    true
}
