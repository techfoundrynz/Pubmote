//! The catalog of the pets, as the server sends it.
use pm_core::{pet_player::Animation, pets::*};

#[test]
fn reads_the_first_pet() {
    let text = r#"{"page":2,"pages":37,"pets":[{"id":"byte-cat_1","name":"Byte Cat"},{"id":"b","name":"B"}]}"#;
    assert_eq!(parse_catalog(text), Some(Pet { id: "byte-cat_1".into(), name: "Byte Cat".into(), pages: 37 }));
    let url = |search| catalog_url("https://api.pubmote.com", search, 2);
    assert_eq!(url(""), "https://api.pubmote.com/pets/catalog?page=2&pageSize=1&q=");
    assert_eq!(url("a &#%/9"), "https://api.pubmote.com/pets/catalog?page=2&pageSize=1&q=a%20%26%23%25%2F9");
    let url = pet_url("https://api.pubmote.com", "byte-cat_1");
    assert_eq!(url, format!("https://api.pubmote.com/pets/{}/byte-cat_1.png", PET_FRAME.0));
}
#[test]
fn refuses_everything_else() {
    let catalog =
        |pages: &str, id: &str, name: &str| format!(r#"{{"pages":{pages},"pets":[{{"id":"{id}","name":"{name}"}}]}}"#);
    assert!(parse_catalog(&catalog("1", "a", "A")).is_some());
    let long = "a".repeat(81);
    for (pages, id, name) in [
        ("0", "a", "A"),
        ("10001", "a", "A"),
        ("\"1\"", "a", "A"),
        ("1", "", "A"),
        ("1", "../ota", "A"),
        ("1", "a?b", "A"),
        ("1", &long, "A"),
        ("1", "a", ""),
        ("1", "a", "K\u{e4}tzchen"),
        ("1", "a", &long),
    ] {
        assert_eq!(parse_catalog(&catalog(pages, id, name)), None, "{pages} {id} {name}");
    }
    for text in ["", "[]", r#"{"pages":1}"#, r#"{"pages":1,"pets":[]}"#, &"[".repeat(1000)] {
        assert_eq!(parse_catalog(text), None);
    }
}
/// Reads the file in pieces of this size.
fn decode(file: &[u8], piece: usize) -> Option<PetPicture> {
    let mut decoder = PetDecoder::new().unwrap();
    for end in (0..file.len()).step_by(piece).chain([file.len()]) {
        decoder.read(&file[..end])?;
    }
    decoder.finish()
}
fn color(animation: usize, column: usize) -> u8 {
    (animation * 10 + column) as u8
}
#[track_caller]
fn check(picture: &PetPicture, animation: Animation, column: usize, color: [u8; 4]) {
    assert!(picture.frame(animation, column).eq([color; PET_FRAME.0 * PET_FRAME.1]), "{animation:?} {column}");
}
#[test]
fn unpacks_all_frames_in_pieces_of_any_size() {
    let file = test_file(color);
    for piece in [97, 4096, file.len()] {
        let picture = decode(&file, piece).unwrap();
        for animation in Animation::ALL {
            for column in 0..animation.frames() {
                check(&picture, animation, column, [color(animation as usize, column), 200, 0, 255]);
            }
        }
    }
    // The colors are multiplied with their alpha.
    let picture = decode(&test_file(|_, column| 255 - column as u8), 4096).unwrap();
    check(&picture, Animation::Idle, 0, [0; 4]);
    check(&picture, Animation::Idle, 1, [51, 40, 0, 51]);
}
#[test]
fn shows_the_first_animation_before_the_rest() {
    let file = test_file(color);
    let mut decoder = PetDecoder::new().unwrap();
    let end = (0..file.len()).step_by(100).find(|end| {
        decoder.read(&file[..*end]).unwrap();
        decoder.has(Animation::Idle)
    });
    assert!(end.unwrap() < file.len() / 8);
    let picture = decoder.preview().unwrap();
    check(&picture, Animation::Idle, 5, [5, 200, 0, 255]);
    check(&picture, Animation::Wave, 1, [0, 200, 0, 255]);
    assert!(decoder.finish().is_none());
}
#[test]
fn refuses_other_files() {
    let file = test_file(color);
    let with = |at: usize, byte: u8| {
        let mut file = file.clone();
        file[at] = byte;
        file
    };
    let pixels = file.windows(4).position(|w| w == b"IDAT").unwrap() + 4;
    for bad in [
        vec![],
        file[..file.len() / 2].to_vec(),
        // Another width, more bits, a chunk that is too long, no zlib.
        with(19, 1),
        with(24, 16),
        with(33, 1),
        with(pixels, 0),
        vec![0; 100_000],
        vec![255; 100_000],
    ] {
        assert!(decode(&bad, 4096).is_none());
    }
}
