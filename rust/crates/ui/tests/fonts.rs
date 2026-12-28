//! Port of the compiler check in tests/test_slint_fonts.py: the font plan must not drop the letters of
//! the wordmark. The plan itself is checked by tests/tools/test_fonts.py.

/// What the Slint compiler wrote for the board of this build.
const GENERATED: &str = include_str!(env!("SLINT_INCLUDE_GENERATED"));

fn wordmark_px(width: i32) -> i32 {
    (54.0 * width as f64 / 240.0 + 0.5) as i32
}

/// The number right after `text`.
fn number_after(source: &str, text: &str) -> i32 {
    let start = source.find(text).unwrap_or_else(|| panic!("no {text}")) + text.len();
    source[start..].chars().take_while(char::is_ascii_digit).collect::<String>().parse().unwrap()
}
#[test]
fn compiler_embeds_pixels_for_each_wordmark_letter() {
    // The generator puts spaces between all tokens, in places that may change.
    let source: String = GENERATED.split_whitespace().collect();
    let font = &source[source.find("from_slice(\"SairaThinSemiBold\"").expect("no Saira font")..];
    let size = wordmark_px(pm_board::HOR_RES.min(pm_board::VER_RES) as i32);
    let glyphs = &font[font.find(&format!("pixel_size:{size}i16")).expect("wordmark size is missing")..];
    let glyphs: Vec<&str> = glyphs.split("BitmapGlyph{").skip(1).collect();
    for letter in "pubmote".chars() {
        let glyph = glyphs[number_after(font, &format!("code_point:'{letter}',glyph_index:")) as usize];
        assert!(number_after(glyph, "width:") > 0, "{letter}: {}", &glyph[..100]);
        assert!(number_after(glyph, "staticDATA:[u8;") > 0, "{letter}: {}", &glyph[..100]);
    }
}
