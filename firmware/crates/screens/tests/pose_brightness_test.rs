//! The brightness of the Stats page by the pose of the remote, and what the page leaves behind. Boards with and
//! without an IMU behave differently, so run it for both.
use pm_board::{HOR_RES, IMU_ENABLED, VER_RES};
use pm_drivers::panel::PANEL;
use pm_hal::{fake, time};
use pm_screens::{
    display::{
        event_loop::fake::Ui,
        panel::{display_get_bl_level, display_get_hbm, display_set_bl_level, display_supports_hbm},
    },
    screens::stats_screen::{handle_imu_gesture, stats_screen_refresh_brightness},
    ui_operation::{ui_processing_active, ui_processing_begin, ui_processing_end},
};
use pm_services::imu::ImuGesture;
use pm_services::settings_console::CHECKS;
use pm_settings::{dimming::*, records::*, state::*, store::nvs_write_int, types::*};
use pm_ui::Screen;

#[test]
fn level_hbm_and_supported_modes() {
    use DimmingMode::{Dim, Off, ScreenOff};
    use HbmMode::{Always, Raised};
    for level in [0, 1, 10, 101, 255] {
        assert_eq!(pose_brightness_level(Off, level, false, false, false, true), level);
        assert_eq!(pose_brightness_level(Dim, level, true, false, false, true), level);
        assert_eq!(pose_brightness_level(Dim, level, false, false, false, true), level / 2);
        assert_eq!(pose_brightness_level(ScreenOff, level, false, false, false, true), 0);
        assert_eq!(pose_brightness_level(ScreenOff, level, true, false, false, true), level);
        assert_eq!(pose_brightness_level(ScreenOff, level, false, true, false, true), level);
        assert_eq!(pose_brightness_level(ScreenOff, level, false, false, true, true), level);
        assert_eq!(pose_brightness_level(ScreenOff, level, false, false, false, false), level);
    }
    assert!(pose_brightness_hbm(Raised, true, false, false, true, true));
    assert!(!pose_brightness_hbm(Raised, false, false, false, true, true));
    assert!(!pose_brightness_hbm(Raised, true, false, false, false, true));
    assert!(!pose_brightness_hbm(Raised, true, false, false, true, false));
    assert!(pose_brightness_hbm(Always, false, false, false, false, true));
    assert!(!pose_brightness_hbm(Always, false, false, false, true, false));
    assert!(!dimming_mode_supported(Dim, false) && dimming_mode_supported(Dim, true));
    assert!(hbm_mode_supported(Always, false, true));
    assert!(!hbm_mode_supported(Raised, false, true));
}

/// The gesture arrives at `ms`, and the UI task handles it.
fn pose(ui: &Ui, gesture: ImuGesture, ms: i64) {
    ui.advance_ms((ms - time::now_ms()) as u64);
    handle_imu_gesture(gesture);
    ui.run_pending();
}
fn open(ui: &Ui, screen: Screen) {
    ui.state().set_screen(screen);
    ui.run_pending();
}
fn now() -> (u8, bool) {
    (display_get_bl_level(), display_get_hbm())
}
/// The brightness while the remote hangs down.
fn lowered(with_imu: u8, without: u8) -> u8 {
    if IMU_ENABLED { with_imu } else { without }
}

#[test]
fn stats_brightness_follows_the_pose() {
    use ImuGesture::{Lowered, Raised};
    let _g = fake::start();
    fake::lcd::attach_panel(HOR_RES as usize, VER_RES as usize, PANEL.gap);
    let ui = Ui::new();
    let _panel = ui.event_loop(); // Brightness needs a running panel.
    ui.start_navigation();
    settings_set_pocket_mode(PocketMode::Disabled);
    settings_set_bl_level(200);
    settings_set_dimming_mode(DimmingMode::Dim);
    let start = time::now_ms();
    open(&ui, Screen::Stats);
    assert_eq!(now(), (lowered(100, 200), false));
    pose(&ui, Raised, start + 50);
    assert_eq!(now(), (200, false));
    pose(&ui, Lowered, start + 100);
    assert_eq!(now(), (200, false)); // Debounce both directions.
    pose(&ui, Lowered, start + 550);
    assert_eq!(now(), (lowered(100, 200), false));
    settings_set_bl_level(101);
    stats_screen_refresh_brightness();
    assert_eq!(now(), (lowered(50, 101), false)); // Use new saved level immediately.
    settings_set_dimming_mode(DimmingMode::ScreenOff);
    stats_screen_refresh_brightness();
    assert_eq!(now(), (lowered(0, 101), false));
    pose(&ui, Raised, start + 1600);
    assert_eq!(now(), (101, false));
    pose(&ui, Lowered, start + 2100);
    assert_eq!(now(), (lowered(0, 101), false));

    ui.state().set_show_confirm_dialog(true);
    pose(&ui, Lowered, start + 2150);
    assert_eq!(now(), (101, false)); // Dialogs bypass debounce and remain readable.
    ui.state().set_show_confirm_dialog(false);
    settings_set_pocket_mode(PocketMode::Enabled);
    pose(&ui, Lowered, start + 2200);
    assert_eq!(now(), (101, false));
    settings_set_pocket_mode(PocketMode::Disabled);
    assert!(ui_processing_begin("Saving..."));
    pose(&ui, Lowered, start + 2250);
    assert_eq!(now(), (101, false));
    ui_processing_end(None);
    ui.advance_ms(500);
    assert!(!ui_processing_active());

    settings_set_dimming_mode(DimmingMode::Off);
    stats_screen_refresh_brightness();
    assert_eq!(now(), (101, false));
    settings_set_dimming_mode(DimmingMode::ScreenOff);
    stats_screen_refresh_brightness();
    assert_eq!(now(), (lowered(0, 101), false));
    handle_imu_gesture(Raised); // Queue work from the old Stats session.
    open(&ui, Screen::Menu);
    assert_eq!(now(), (101, false));
    display_set_bl_level(0); // Another screen's own brightness must not be overwritten.
    stats_screen_refresh_brightness();
    pose(&ui, Raised, start + 2900);
    assert_eq!(now(), (0, false));

    open(&ui, Screen::Stats);
    assert_eq!(now(), (lowered(0, 101), false));
    open(&ui, Screen::Menu);
    assert_eq!(now(), (101, false));
    pose(&ui, Lowered, start + 3000);
    assert_eq!(now(), (101, false));
    assert_eq!(settings_get_device().bl_level, 101); // Temporary overrides never change saved brightness.

    settings_set_dimming_mode(DimmingMode::Off);
    settings_set_hbm_mode(HbmMode::Raised);
    open(&ui, Screen::Stats);
    assert_eq!(now(), (101, false));
    let hbm = display_supports_hbm();
    pose(&ui, Raised, start + 4000);
    assert_eq!(now(), (101, hbm && IMU_ENABLED));
    pose(&ui, Lowered, start + 4500);
    assert_eq!(now(), (101, false));
    pose(&ui, Raised, start + 5000);
    ui.state().set_show_confirm_dialog(true);
    pose(&ui, Raised, start + 5050);
    assert_eq!(now(), (101, false)); // Dialog suppresses automatic HBM immediately.
    ui.state().set_show_confirm_dialog(false);
    settings_set_hbm_mode(HbmMode::Always);
    stats_screen_refresh_brightness();
    assert_eq!(now(), (101, hbm)); // Permanent HBM does not require an IMU.
    pose(&ui, Lowered, start + 6000);
    assert_eq!(now(), (101, hbm));
    open(&ui, Screen::Menu);
    assert_eq!(now(), (101, hbm)); // Permanent mode survives leaving Stats.
    open(&ui, Screen::Stats);
    settings_set_dimming_mode(DimmingMode::Dim);
    stats_screen_refresh_brightness();
    assert_eq!(now(), (lowered(50, 101), hbm && !IMU_ENABLED)); // Lowered: dark wins over bright.
    pose(&ui, Raised, start + 7000);
    assert_eq!(now(), (101, hbm));
}

/// Work that an old visit of Stats queued must not change the next one.
#[test]
fn a_pose_from_an_old_stats_session_is_dropped() {
    use pm_screens::screens::stats_screen::{setup_stats_properties, teardown_stats_properties};
    let _g = fake::start();
    fake::lcd::attach_panel(HOR_RES as usize, VER_RES as usize, PANEL.gap);
    let ui = Ui::new();
    let _panel = ui.event_loop();
    ui.start_navigation();
    settings_set_pocket_mode(PocketMode::Disabled);
    settings_set_bl_level(101);
    settings_set_dimming_mode(DimmingMode::ScreenOff);
    settings_set_hbm_mode(HbmMode::Off); // The other test may have changed it.
    open(&ui, Screen::Stats);
    handle_imu_gesture(ImuGesture::Raised);
    teardown_stats_properties();
    assert_eq!(now(), (101, false));
    setup_stats_properties();
    ui.run_pending();
    assert_eq!(now(), (lowered(0, 101), false));
}

/// Which saved modes are used, for hardware with and without an IMU or HBM.
#[test]
fn saved_mode_loading() {
    use DimmingMode::{Dim, Off, ScreenOff};
    use HbmMode::{Always, Raised};
    let _g = fake::start();
    settings_init(&CHECKS);
    let load = |imu: bool, hbm: bool| {
        let checks = match (imu, hbm) {
            (true, true) => SettingsChecks {
                dimming_mode_supported: |mode| dimming_mode_supported(mode, true),
                hbm_mode_supported: |mode| hbm_mode_supported(mode, true, true),
                validate_pins: |_| Ok(()),
            },
            (false, true) => SettingsChecks {
                dimming_mode_supported: |mode| dimming_mode_supported(mode, false),
                hbm_mode_supported: |mode| hbm_mode_supported(mode, false, true),
                validate_pins: |_| Ok(()),
            },
            _ => SettingsChecks {
                dimming_mode_supported: |mode| dimming_mode_supported(mode, true),
                hbm_mode_supported: |mode| hbm_mode_supported(mode, true, false),
                validate_pins: |_| Ok(()),
            },
        };
        let device = settings_load(&checks).device;
        (device.dimming_mode, device.hbm_mode)
    };
    assert_eq!((load(true, true), load(false, true)), ((Off, HbmMode::Off), (Off, HbmMode::Off)));
    // Firmware up to 0.13 kept the high brightness as the numbers 3 and 4 of the dimming.
    for (saved, with, without) in [
        (0, (Off, HbmMode::Off), (Off, HbmMode::Off)),
        (1, (Dim, HbmMode::Off), (Off, HbmMode::Off)),
        (2, (ScreenOff, HbmMode::Off), (Off, HbmMode::Off)),
        (3, (Off, Raised), (Off, HbmMode::Off)),
        (4, (Off, Always), (Off, Always)),
        (99, (Off, HbmMode::Off), (Off, HbmMode::Off)),
    ] {
        nvs_write_int("dimming_mode", saved).unwrap();
        assert_eq!((load(true, true), load(false, true)), (with, without), "{saved}");
    }
    nvs_write_int("dimming_mode", 4).unwrap();
    assert_eq!(load(true, false), (Off, HbmMode::Off));
    nvs_write_int("hbm_mode", 1).unwrap(); // Counts more than the old number.
    assert_eq!(load(true, true), (Off, Raised));
}
