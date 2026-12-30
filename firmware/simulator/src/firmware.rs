//! Starts the firmware and reaches into it where the controls need more than hardware.
use crate::receiver::Mac;
use pm_control::boards::save_pairing_data;
use pm_hal::EspResult;
use pm_screens::{display::event_loop::invoke_from_event_loop, ui::slint_window::get_slint_window};
use pm_services::settings_console::CHECKS;
use pm_settings::{
    input_state::settings_store_input_state,
    records::{settings_flush, settings_init},
    state::{settings_get_calibration, settings_get_pairing, settings_get_pins, settings_publish_pairing},
    types::{CalibrationSettings, PairedDevice, PairingSettings},
};
use pm_storage::{
    fs::{self, File, OpenMode},
    game_store::game_store_mount,
};
use pm_ui::{Screen, UiState, slint::ComponentHandle};

/// The task that ESP-IDF calls `main`. It starts all others and ends.
pub fn start() {
    // It has 8 KB on the device. A debug build on a computer needs far more.
    let main = std::thread::Builder::new().name("main".into()).stack_size(16 << 20);
    main.spawn(pm_app::boot::app_main).expect("no thread for the firmware");
}
/// Saves the settings of a remote that is calibrated and paired with this board. Call it before [`start`].
pub fn prepare(mac: Mac, channel: u8, secret: u32, vehicle: u8) -> EspResult {
    settings_init(&CHECKS);
    let full = CalibrationSettings {
        x_min: 1,
        x_max: 4095,
        x_center: 2048,
        y_min: 1,
        y_max: 4095,
        y_center: 2048,
        ..settings_get_calibration()
    };
    settings_store_input_state(&settings_get_pins(), &full)?;
    let mut devices = settings_get_pairing().devices;
    devices[0] = PairedDevice { mac, channel, secret_code: secret, vehicle_type: vehicle };
    settings_publish_pairing(&PairingSettings {
        secret_code: secret,
        remote_addr: mac,
        channel,
        devices,
        device_count: 1,
        default_index: 0,
    });
    save_pairing_data();
    pm_hal::exec::block_on(settings_flush());
    Ok(())
}
/// Formats the file system and copies the games of the repository into it. Call it before [`start`].
pub fn install_games() -> std::io::Result<()> {
    fs::format().map_err(|e| std::io::Error::other(e.to_string()))?;
    let failed = |e| std::io::Error::other(format!("{e:?}"));
    if !game_store_mount() {
        return Err(std::io::Error::other("cannot mount"));
    }
    for entry in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../fs/games"))? {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "lua") {
            let to = format!("/games/{}", path.file_name().unwrap().display());
            let mut file = File::open(&to, OpenMode::Write).map_err(failed)?;
            file.write(&std::fs::read(path)?).and_then(|()| file.close()).map_err(failed)?;
        }
    }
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
        "pets" => Screen::Pets,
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
