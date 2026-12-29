//! Runs the firmware on a computer. See `firmware/docs/areas/tools.md`.
pub mod access_point;
pub mod commands;
pub mod devices;
pub mod firmware;
pub mod fixtures;
pub mod hardware;
pub mod receiver;
pub mod simulation;

use pm_screens::display::event_loop::fake::Frame;
use pm_simulator_link::Picture;

/// Writes what the panel shows as a PNG file.
pub fn write_png(path: &std::path::Path, picture: &Picture) -> std::io::Result<()> {
    let pixels = picture.rgb().as_chunks().0.iter().map(|[r, g, b]| pm_ui::slint::Rgb8Pixel::new(*r, *g, *b)).collect();
    let frame = Frame { width: picture.width as usize, height: picture.height as usize, pixels };
    std::fs::write(path, frame.png())
}
