//! The installed pet in the fake flash.
use pm_core::{pet_player::Animation, pets::*};
use pm_hal::{
    EspErr,
    exec::block_on,
    fake::{self, flash, nvs},
};
use pm_services::pet_store::*;
use pm_storage::fs;

const LITTLEFS: u32 = 0xDF_0000;

fn install(name: &str, pixel: u8) -> pm_hal::EspResult {
    block_on(pet_install(name.into(), format!("id-{pixel}"), test_file(|_, _| pixel).into()))
}
/// Name, whether it is shown, and the value of all pixels.
fn installed() -> Option<(String, bool, u8)> {
    let pet = pet_installed()?;
    let picture = pet_picture(&pet).unwrap();
    let [pixel, ..] = picture.frame(Animation::Idle, 0).next()?;
    assert!(picture.frame(Animation::Review, 5).all(|color| color == [pixel, 200, 0, 255]));
    assert_eq!(pet.id, format!("id-{pixel}"));
    Some((pet.name, pet.enabled, pixel))
}
/// Forgets what is in RAM and keeps the flash.
fn reboot() {
    flash::fail_after(None);
    flash::load(LITTLEFS, &flash::content(LITTLEFS, 0x20_0000));
}

#[test]
fn installs_replaces_and_hides() {
    let _g = fake::start();
    fs::format().unwrap();
    assert_eq!(pet_installed(), None);
    assert_eq!(pet_set_enabled(true), Err(EspErr::NOT_FOUND));
    install("Cat", 1).unwrap();
    assert_eq!(installed(), Some(("Cat".into(), true, 1)));
    pet_set_enabled(false).unwrap();
    reboot();
    assert_eq!(installed(), Some(("Cat".into(), false, 1)));
    // A new pet is shown, and uses the two files in turns.
    for pixel in 2..5 {
        install("Dog", pixel).unwrap();
        reboot();
        assert_eq!(installed(), Some(("Dog".into(), true, pixel)));
    }
    assert_eq!(fs::read_dir("/pets").unwrap().len(), 1, "the old one is gone");
}
#[test]
fn replaces_the_old_pet_first_if_there_is_no_room_for_both() {
    let _g = fake::start();
    fs::format().unwrap();
    let big = |byte: u8| {
        let mut file = test_file(|_, _| byte);
        file.resize(PET_FILE_MAX, 0);
        block_on(pet_install("Big".into(), format!("id-{byte}"), file.into()))
    };
    for byte in 1..4 {
        big(byte).unwrap();
        reboot();
        assert_eq!(installed(), Some(("Big".into(), true, byte)));
    }
}
#[test]
fn a_failure_keeps_the_old_pet() {
    let _g = fake::start();
    fs::format().unwrap();
    install("Cat", 1).unwrap();
    // The power is lost at some points of the write.
    for writes in [0, 1, 5, 20] {
        flash::fail_after(Some(writes));
        assert_eq!(install("Dog", 2), Err(EspErr::FAIL), "{writes}");
        reboot();
        assert_eq!(installed(), Some(("Cat".into(), true, 1)), "{writes}");
    }
    nvs::fail_writes(Some(EspErr::FAIL));
    assert!(install("Dog", 2).is_err());
    nvs::fail_writes(None);
    assert_eq!(installed(), Some(("Cat".into(), true, 1)));
    install("Dog", 2).unwrap();
    assert_eq!(installed(), Some(("Dog".into(), true, 2)));
}
#[test]
fn refuses_a_long_name_and_a_flash_without_files() {
    let _g = fake::start();
    // Never formats: the user could have games in a damaged partition.
    assert_eq!(install("Cat", 1), Err(EspErr::NOT_FOUND));
    fs::format().unwrap();
    assert_eq!(install(&"a".repeat(PET_NAME_MAX + 1), 1), Err(EspErr::INVALID_ARG));
    assert_eq!(pet_installed(), None);
    install("Cat", 1).unwrap();
    let picture = || pet_picture(&pet_installed().unwrap()).err();
    assert_eq!(picture(), None);
    // Too short, and gone.
    let mut file = fs::File::open("/pets/slot0", fs::OpenMode::Write).unwrap();
    file.write(b"PNG").and_then(|()| file.close()).unwrap();
    assert_eq!(picture(), Some(EspErr::NOT_FOUND));
    fs::remove("/pets/slot0").unwrap();
    assert_eq!(picture(), Some(EspErr::NOT_FOUND));
}
