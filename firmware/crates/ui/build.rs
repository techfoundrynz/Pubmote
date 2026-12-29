//! Compiles the pages in `firmware/slint`.
fn main() {
    let scale = pm_board::HOR_RES.min(pm_board::VER_RES) as f32 / 240.0;
    let px = |size: i32| (size as f32 * scale + 0.5) as i32;
    // Every size of the text in the pages, and the characters that the large ones need. tests/fonts.rs draws them.
    let mut sizes: Vec<i32> = [10, 11, 12, 14, 28, 48, 54, 64].map(px).into_iter().filter(|s| *s <= 250).collect();
    sizes.sort();
    sizes.dedup();
    let join = |v: &[i32], sep: &str| v.iter().map(i32::to_string).collect::<Vec<_>>().join(sep);
    let small = join(&[10, 11, 12, 14, 28].map(px), "/");
    let digits = "0123456789.,- ";
    let plan = format!(
        "Saira Thin SemiBold={small}/{}:{digits}/{}:pubmote /{}:{digits};JetBrains Mono Medium={small};lucide=@own/{}",
        px(48),
        px(54),
        px(64),
        px(14)
    );
    // SAFETY: the build script is still single-threaded here.
    unsafe {
        std::env::set_var("SLINT_FONT_SIZES", join(&sizes, ","));
        std::env::set_var("SLINT_FONT_PLAN", plan);
    }
    let slint = "../../slint";
    // For the `slint!` macro in the tests: the UI needs embedded images.
    println!("cargo:rustc-env=SLINT_EMBED_TEXTURES=1");
    // tests/tools/compare_ui.py: whole font files in place of bitmaps, to tell font effects from others.
    println!("cargo:rerun-if-env-changed=PUBMOTE_FONT_FILES");
    let resources = match std::env::var_os("PUBMOTE_FONT_FILES") {
        Some(_) => slint_build::EmbedResourcesKind::EmbedFiles,
        None => slint_build::EmbedResourcesKind::EmbedForSoftwareRenderer,
    };
    let config = slint_build::CompilerConfiguration::new()
        .embed_resources(resources)
        .with_include_paths(vec![slint.into(), format!("{slint}/ui").into()]);
    slint_build::compile_with_config(format!("{slint}/app-window.slint"), config).unwrap();
}
