//! Starts the firmware and reaches into it where the controls need more than hardware.
use crate::receiver::Mac;
use pm_control::boards::save_pairing_data;
use pm_core::pets::PetPicture;
use pm_hal::EspResult;
use pm_screens::{
    display::event_loop::invoke_from_event_loop,
    screens::game_screen::{game_refresh_catalog, setup_game_properties, teardown_game_properties},
    ui::slint_window::get_slint_window,
};
use pm_services::{pet_store::pet_install, settings_console::CHECKS};
use pm_settings::{
    input_state::settings_store_input_state,
    records::{settings_flush, settings_init},
    state::{settings_get_calibration, settings_get_pairing, settings_get_pins, settings_publish_pairing},
    types::{CalibrationSettings, PairedDevice, PairingSettings},
};
use pm_storage::{
    fs::{self, File, FsResult, OpenMode},
    game_store::{game_store_metadata, game_store_mount},
};
use pm_ui::{Screen, UiState, slint::ComponentHandle};
use std::{
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
};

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
/// Installs a pet as the server sends it. Call it after [`Games::install`] and before [`start`].
pub fn install_pet(file: &Path) -> io::Result<()> {
    let picture = PetPicture::new(std::fs::read(file)?).ok_or(io::ErrorKind::InvalidData)?;
    let name = file.file_stem().unwrap_or_default().to_string_lossy().into();
    pm_hal::exec::block_on(pet_install(name, picture)).map_err(|e| io::Error::other(e.to_string()))
}
/// The games of the remote, which follow the Lua files in a folder.
pub struct Games {
    folder: PathBuf,
    /// Source code by file name.
    installed: BTreeMap<String, Vec<u8>>,
}
impl Games {
    /// Formats the file system and copies all games into it. Call it before [`start`].
    pub fn install(folder: PathBuf) -> io::Result<Games> {
        fs::format().map_err(|e| io::Error::other(e.to_string()))?;
        if !game_store_mount() {
            return Err(io::Error::other("cannot mount"));
        }
        let mut games = Games { folder, installed: BTreeMap::new() };
        let files = games.read()?;
        games.write(files).map_err(|e| io::Error::other(format!("{e:?}")))?;
        Ok(games)
    }
    fn read(&self) -> io::Result<BTreeMap<String, Vec<u8>>> {
        let mut files = BTreeMap::new();
        for entry in std::fs::read_dir(&self.folder)? {
            let path = entry?.path();
            if path.extension().is_some_and(|e| e == "lua") {
                files.insert(path.file_name().unwrap().display().to_string(), std::fs::read(path)?);
            }
        }
        Ok(files)
    }
    fn write(&mut self, files: BTreeMap<String, Vec<u8>>) -> FsResult {
        let old = std::mem::replace(&mut self.installed, files);
        for (name, source) in self.installed.iter().filter(|(name, source)| old.get(*name) != Some(source)) {
            if game_store_metadata(source).is_none_or(|game| format!("{}.lua", game.id) != *name) {
                eprintln!("{name} is not in the Arcade: its first line is wrong, see docs/installable-games.md");
            }
            let mut file = File::open(&format!("/games/{name}"), OpenMode::Write)?;
            file.write(source)?;
            file.close()?;
        }
        for name in old.keys().filter(|name| !self.installed.contains_key(*name)) {
            fs::remove(&format!("/games/{name}"))?;
        }
        Ok(())
    }
    /// Copies the games that changed. A game on the screen starts again.
    pub fn update(&mut self) {
        // An editor that saves may lock or empty the file for a moment. The next call gets it.
        let Ok(files) = self.read() else { return };
        if files == self.installed || files.values().any(Vec::is_empty) {
            return;
        }
        match self.write(files) {
            Ok(()) => println!("The games were loaded again."),
            Err(error) => eprintln!("cannot copy the games: {error:?}"),
        }
        invoke_from_event_loop(|| match get_slint_window().map(|ui| ui.global::<UiState>().get_screen()) {
            Some(Screen::Game) => {
                teardown_game_properties();
                setup_game_properties();
            }
            Some(Screen::Games) => game_refresh_catalog(),
            _ => {}
        });
    }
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
