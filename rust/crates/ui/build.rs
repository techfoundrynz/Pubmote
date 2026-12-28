//! Compiles the `.slint` files of the C++ firmware, unchanged.
include!("fonts.rs");

fn main() {
    println!("cargo:rerun-if-changed=fonts.rs");
    let (sizes, plan) = font_settings(pm_board::HOR_RES.min(pm_board::VER_RES) as f64 / 240.0);
    // SAFETY: the build script is still single-threaded here.
    unsafe {
        std::env::set_var("SLINT_FONT_SIZES", sizes);
        std::env::set_var("SLINT_FONT_PLAN", plan);
    }
    // For the `slint!` macro in the tests: the UI needs embedded images.
    println!("cargo:rustc-env=SLINT_EMBED_TEXTURES=1");
    let slint = "../../../firmware/src/slint";
    let config = slint_build::CompilerConfiguration::new()
        .embed_resources(slint_build::EmbedResourcesKind::EmbedForSoftwareRenderer)
        .with_include_paths(vec![slint.into(), format!("{slint}/ui").into()]);
    slint_build::compile_with_config(format!("{slint}/app-window.slint"), config).unwrap();
}
