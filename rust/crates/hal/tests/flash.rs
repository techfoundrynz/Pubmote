use pm_hal::{EspErr, fake, flash::*};

fn hex(text: &str) -> Vec<u8> {
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap()).collect()
}

#[test]
fn partition_table() {
    let _g = fake::start();
    let all: Vec<_> = partitions().unwrap().iter().map(|p| (p.label().to_string(), p.address, p.size)).collect();
    let csv = include_str!("../../../../firmware/partitions_16MB.csv");
    let number = |t: &str| u32::from_str_radix(t.trim().trim_start_matches("0x"), 16).unwrap();
    let expected: Vec<_> = csv
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .map(|l| l.split(',').collect::<Vec<_>>())
        .map(|f| (f[0].trim().to_string(), number(f[3]), number(f[4])))
        .collect();
    assert_eq!(all, expected);
    assert_eq!(find(TYPE_DATA, Some(DATA_LITTLEFS), None).unwrap().label(), "littlefs");
    assert_eq!(find(TYPE_DATA, None, Some("coredump")).unwrap().subtype, DATA_COREDUMP);
    assert_eq!(find(TYPE_APP, Some(APP_FACTORY), None), None);
    fake::flash::load(0x8000, &[0xff; 4096]);
    assert_eq!(partitions(), Err(EspErr::NOT_FOUND));
}

#[test]
fn partition_limits_and_error_codes() {
    let _g = fake::start();
    let nvs = find(TYPE_DATA, Some(DATA_NVS), None).unwrap();
    let mut data = [0; 8];
    nvs.write(3, b"abcde").unwrap();
    nvs.read(0, &mut data).unwrap();
    assert_eq!(&data, b"\xff\xff\xffabcde");
    assert_eq!(fake::flash::content(0x9003, 5), b"abcde");
    assert_eq!(nvs.read(0x5001, &mut data), Err(EspErr::INVALID_ARG));
    assert_eq!(nvs.read(0x4ff9, &mut data), Err(EspErr::INVALID_SIZE));
    assert_eq!(nvs.write(0x5000, &data), Err(EspErr::INVALID_SIZE));
    assert_eq!(nvs.erase(0x5000, 4096), Err(EspErr::INVALID_SIZE));
    assert_eq!(nvs.erase(100, 4096), Err(EspErr::INVALID_ARG));
    assert_eq!(nvs.erase(0, 100), Err(EspErr::INVALID_SIZE));
    // Writing only clears bits, and an erase only touches its own sectors.
    nvs.write(0, &[0x0f]).unwrap();
    nvs.write(0, &[0xf0]).unwrap();
    nvs.write(4096, &[1]).unwrap();
    assert_eq!(fake::flash::content(0x9000, 1), [0]);
    nvs.erase(0, 4096).unwrap();
    assert_eq!(fake::flash::content(0x9000, 1), [0xff]);
    assert_eq!(fake::flash::content(0xA000, 1), [1]);
    assert_eq!(read(size() - 4, &mut data), Err(EspErr::INVALID_ARG));
}

/// Every case is an `otadata` content, and what ESP-IDF answers and leaves in flash.
#[test]
fn boot_selection_is_the_same_as_in_esp_idf() {
    let _g = fake::start();
    let cases = include_str!("../../../tests/golden/ota/boot_select.txt");
    assert!(cases.lines().count() > 200);
    for case in cases.lines() {
        let f: Vec<&str> = case.split_whitespace().collect();
        let address = |text: &str| Some(u32::from_str_radix(text, 16).unwrap()).filter(|a| *a != 0);
        fake::flash::load(0xE000, &hex(f[0]));
        fake::flash::load(0xF000, &hex(f[1]));
        assert_eq!(boot_partition().map(|p| p.address), address(f[2]), "{case}");
        let slot: u8 = f[3].parse().unwrap();
        let mut target = find(TYPE_APP, Some(APP_OTA_0), None).unwrap();
        target.subtype = APP_OTA_0 + slot;
        let code = set_boot_partition(&target).err().map_or(0, |e| e.0);
        assert_eq!(code, i32::from_str_radix(f[4], 16).unwrap(), "{case}");
        assert_eq!(fake::flash::content(0xE000, 32), hex(f[5]), "{case}");
        assert_eq!(fake::flash::content(0xF000, 32), hex(f[6]), "{case}");
        assert_eq!(boot_partition().map(|p| p.address), address(f[7]), "{case}");
    }
}

#[test]
fn updates_alternate_between_the_slots() {
    let _g = fake::start();
    let app = |label| find(TYPE_APP, None, Some(label)).unwrap();
    assert_eq!(running_partition(), Some(app("app0")));
    for (running, next) in [("app0", "app1"), ("app1", "app0"), ("app0", "app1")] {
        fake::flash::set_running_address(app(running).address);
        assert_eq!(next_update_partition(), Some(app(next)));
        set_boot_partition(&app(next)).unwrap();
        assert_eq!(boot_partition(), Some(app(next)));
    }
    assert_eq!(set_boot_partition(&find(TYPE_DATA, None, Some("nvs")).unwrap()), Err(EspErr::INVALID_ARG));
}

#[test]
fn power_loss_while_selecting_keeps_a_bootable_slot() {
    let _g = fake::start();
    let (a, b) = (find(TYPE_APP, None, Some("app0")).unwrap(), find(TYPE_APP, None, Some("app1")).unwrap());
    set_boot_partition(&b).unwrap();
    set_boot_partition(&a).unwrap();
    for ops in 0..2 {
        fake::flash::fail_after(Some(ops));
        assert_eq!(set_boot_partition(&b), Err(EspErr::FLASH_OP_FAIL));
        fake::flash::fail_after(None);
        assert_eq!(boot_partition(), Some(a));
    }
}
