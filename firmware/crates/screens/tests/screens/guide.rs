//! The QR code of the setup guide, read from the panel like a phone does.
use super::support::*;
use pm_hal::fake;
use pm_ui::{
    Screen, Theme,
    slint::{ComponentHandle, platform::Key},
};

/// Reads the only code on the panel. A round panel shows nothing outside of its circle.
#[track_caller]
fn scan(app: &App) -> String {
    let frame = app.ui.render();
    let (width, height) = (frame.width, frame.height);
    let square = app.ui.window().global::<Theme>().get_is_square_mode();
    let mut image = rqrr::PreparedImage::prepare_from_greyscale(width, height, |x, y| {
        let from_center = (x as f32 - width as f32 / 2.0).hypot(y as f32 - height as f32 / 2.0);
        if square || from_center < width as f32 / 2.0 { frame.pixel(x, y).g } else { 0 }
    });
    let grids = image.detect_grids();
    assert_eq!(grids.len(), 1);
    grids[0].decode().unwrap().1
}

#[test]
fn a_phone_can_read_the_code_of_the_guide() {
    let _g = fake::start();
    let app = App::new();
    app.open(Screen::Stats);
    app.state().set_calibration_prompt(true);
    app.ui.advance_ms(500);
    assert_eq!(scan(&app), "HTTPS://PUBMOTE.COM/START");

    app.state().set_calibration_prompt(false);
    app.open(Screen::About);
    app.ui.advance_ms(500);
    let (x, y) = (pm_board::HOR_RES as f32, pm_board::VER_RES as f32 * 0.4);
    app.ui.touch(&[(x * 0.8, y), (x * 0.5, y), (x * 0.2, y), (x * 0.2, y)]);
    app.ui.advance_ms(500);
    assert_eq!(scan(&app), "HTTPS://PUBMOTE.COM/START");
}

#[test]
fn the_welcome_leads_to_the_calibration() {
    let _g = fake::start();
    let app = App::new();
    app.open(Screen::Stats);
    app.ui.advance_ms(500);
    app.ui.key(Key::Return); // The first key only shows the focus.
    for (keys, screen) in [(&[Key::Return][..], Screen::Stats), (&[Key::Tab, Key::Return], Screen::InputCalibration)] {
        app.state().set_calibration_prompt(true);
        app.ui.advance_ms(500);
        for key in keys {
            app.ui.key(*key);
            app.ui.advance_ms(100);
        }
        assert!(!app.state().get_calibration_prompt());
        app.assert_screen(screen);
    }
}
