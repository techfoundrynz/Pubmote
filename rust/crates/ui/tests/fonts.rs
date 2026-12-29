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
/// The letters of the font, in the order of its glyphs.
fn code_points(font: &str) -> Vec<char> {
    let start = font.find("usize]=[").expect("no letters") + "usize]=[".len();
    let mut rest = &font[start..];
    let mut letters = Vec::new();
    while let Some(literal) = rest.strip_prefix('\'') {
        // `'a',`. Of the space only the quotes are left, and a quote or a backslash comes after a backslash.
        let letter = literal.trim_start_matches('\\').chars().next().unwrap();
        let (letter, end) = match literal.as_bytes() {
            [b'\'', ..] => (' ', 0),
            [b'\\', b'\\', ..] => ('\\', 2),
            [b'\\', ..] => (letter, 1 + letter.len_utf8()),
            _ => (letter, letter.len_utf8()),
        };
        letters.push(letter);
        rest = literal[end..].strip_prefix('\'').expect("no end");
        rest = rest.strip_prefix(',').unwrap_or(rest);
    }
    letters
}
#[test]
fn compiler_embeds_pixels_for_each_wordmark_letter() {
    // The generator puts spaces between all tokens, in places that may change.
    let source: String = GENERATED.split_whitespace().collect();
    let font = &source[source.find("from_slice(b\"SairaThinSemiBold\"").expect("no Saira font")..];
    let letters = code_points(font);
    let size = wordmark_px(pm_board::HOR_RES.min(pm_board::VER_RES) as i32);
    let glyphs = &font[font.find(&format!("pixel_size:{size}i16")).expect("wordmark size is missing")..];
    let glyphs: Vec<&str> = glyphs.split("BitmapGlyph{").skip(1).collect();
    for letter in "pubmote".chars() {
        // The first glyph is for unknown characters.
        let glyph = glyphs[letters.iter().position(|c| *c == letter).expect("letter is missing") + 1];
        assert!(number_after(glyph, "width:") > 0, "{letter}: {}", &glyph[..100]);
        assert!(number_after(glyph, "staticDATA:[u8;") > 0, "{letter}: {}", &glyph[..100]);
    }
}
