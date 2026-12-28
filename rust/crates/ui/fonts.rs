// Font sizes and the characters kept at each size, as in scripts/slint_fonts.py.
// Shared by build.rs and tests/fonts.rs.

/// `SLINT_FONT_SIZES` and `SLINT_FONT_PLAN` for a UI scale (1 is a 240 pixel panel).
fn font_settings(scale: f64) -> (String, String) {
    let px = |size: i32| (size as f64 * scale + 0.5) as i32;
    let mut sizes: Vec<i32> = [10, 11, 12, 14, 28, 48, 54, 64].map(px).into_iter().filter(|s| *s <= 250).collect();
    sizes.sort();
    sizes.dedup();
    let join = |v: &[i32], sep: &str| v.iter().map(i32::to_string).collect::<Vec<_>>().join(sep);
    let small = join(&[10, 11, 12, 14, 28].map(px), "/");
    let digits = "0123456789.,- ";
    // The wordmark needs letters at its own size. Other large text is numeric.
    let plan = format!(
        "Saira Thin SemiBold={small}/{}:{digits}/{}:pubmote /{}:{digits};JetBrains Mono Medium={small};lucide=@own/{}",
        px(48),
        px(54),
        px(64),
        px(14)
    );
    (join(&sizes, ","), plan)
}
