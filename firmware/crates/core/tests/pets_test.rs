//! The catalog of the pets, as the server sends it.
use pm_core::pets::*;

#[test]
fn reads_the_first_pet() {
    let text = r#"{"page":2,"pages":37,"pets":[{"id":"byte-cat_1","name":"Byte Cat"},{"id":"b","name":"B"}]}"#;
    assert_eq!(parse_catalog(text), Some(Pet { id: "byte-cat_1".into(), name: "Byte Cat".into(), pages: 37 }));
    assert_eq!(catalog_url("https://api.pubmote.com", 2), "https://api.pubmote.com/pets/catalog?page=2&pageSize=1");
    assert_eq!(pet_url("https://api.pubmote.com", "byte-cat_1"), "https://api.pubmote.com/pets/byte-cat_1.pet");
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
#[test]
fn a_frame_gets_its_colors() {
    let mut bytes = PET_HEADER.to_vec();
    bytes.extend((0..=255).flat_map(|n| [n, 1, 2, 255]));
    // The color of each pixel is its animation and frame.
    for (row, _y) in (0..9u8).flat_map(|row| (0..PET_FRAME.1).map(move |y| (row, y))) {
        bytes.extend((0..8).flat_map(|column| [row * 10 + column; PET_FRAME.0]));
    }
    assert_eq!(bytes.len(), PET_BYTES);
    let pet = PetPicture::new(bytes.clone()).unwrap();
    for (row, column) in [(0, 0), (1, 7), (8, 0), (8, 7)] {
        let pixels: Vec<_> = pet.frame(row, column).collect();
        assert_eq!(pixels, vec![[(row * 10 + column) as u8, 1, 2, 255]; PET_FRAME.0 * PET_FRAME.1]);
    }
    assert!(PetPicture::new(bytes[..PET_BYTES - 1].to_vec()).is_none());
    bytes[6] = b'1';
    assert!(PetPicture::new(bytes).is_none());
}
