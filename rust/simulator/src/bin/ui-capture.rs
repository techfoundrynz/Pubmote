//! Writes a picture of every screen with fixed example data: `ui-capture <directory>`.
use pm_simulator::fixtures::{SCENARIOS, render};

fn main() -> std::io::Result<()> {
    let output = std::env::args().nth(1).expect("usage: ui-capture <directory>");
    let output = std::path::Path::new(&output);
    std::fs::create_dir_all(output)?;
    let _guard = pm_hal::fake::start();
    for name in SCENARIOS {
        std::fs::write(output.join(format!("{name}.png")), render(name).png())?;
    }
    println!(
        "Wrote {} pictures of {}x{} to {}",
        SCENARIOS.len(),
        pm_board::HOR_RES,
        pm_board::VER_RES,
        output.display()
    );
    Ok(())
}
