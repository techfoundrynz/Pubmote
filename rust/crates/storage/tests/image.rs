//! The image check against the original ESP-IDF code, and the OTA writer on the fake flash.
use pm_hal::{ChipVersion, EspErr, EspResult, exec::block_on, fake, flash};
use pm_storage::{image, ota::OtaWriter};
use std::fs;

const GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/golden/ota/image_check.txt");
const APP0: u32 = 0x1_0000;
const APP1: u32 = 0x70_0000;

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap()).collect()
}
/// Flash with the image at its start and 0xff behind it, limited like a partition.
fn reader(data: &[u8], size: u32) -> impl AsyncFnMut(u32, &mut [u8]) -> EspResult {
    async move |offset, out: &mut [u8]| {
        if offset as usize + out.len() > size as usize {
            return Err(EspErr::INVALID_SIZE);
        }
        for (at, byte) in (offset as usize..).zip(out) {
            *byte = data.get(at).copied().unwrap_or(0xff);
        }
        Ok(())
    }
}
/// A small image that the original code accepts.
fn good_image() -> Vec<u8> {
    unhex(fs::read_to_string(GOLDEN).unwrap().lines().next().unwrap().strip_prefix("image ").unwrap())
}

#[test]
fn same_answers_as_esp_idf() {
    let _g = fake::start();
    let (mut image, mut cases, mut accepted) = (Vec::new(), 0, 0);
    for (number, line) in fs::read_to_string(GOLDEN).unwrap().lines().enumerate() {
        if let Some(hex) = line.strip_prefix("image ") {
            image = unhex(hex);
            continue;
        }
        let fields: Vec<&str> = line.split(' ').collect();
        let numbers: Vec<i64> = [0, 1, 2, 3, 5, 6].iter().map(|i| fields[*i].parse().unwrap()).collect();
        let mut data = image.clone();
        for patch in fields[4].split(',').filter(|p| *p != "-") {
            let (offset, byte) = patch.split_once(':').unwrap();
            data[offset.parse::<usize>().unwrap()] = u8::from_str_radix(byte, 16).unwrap();
        }
        let chip = ChipVersion {
            revision: numbers[1] as u16,
            block_revision: numbers[2] as u16,
            ignore_max_revision: numbers[3] & 1 != 0,
            ignore_max_block_revision: numbers[3] & 2 != 0,
        };
        let size = numbers[0] as u32;
        let result = block_on(image::verify(APP0, size, &chip, reader(&data, size)));
        let expected = if numbers[4] == 0 { Some(numbers[5] as u32) } else { None };
        // Error codes only reach the log as text; the caller gets OTA_VALIDATE_FAILED for each of them.
        assert_eq!(result.ok(), expected, "line {}: {result:?}", number + 1);
        cases += 1;
        accepted += expected.is_some() as u32;
    }
    assert_eq!((cases, accepted), (2655, 788));
}

/// A released C++ image. Not in the repository; PUBMOTE_IMAGE names the file.
#[test]
#[ignore = "needs a firmware image"]
fn accepts_a_released_image() {
    let _g = fake::start();
    let mut data = fs::read(std::env::var("PUBMOTE_IMAGE").unwrap()).unwrap();
    let chip = pm_hal::system::chip_version();
    assert_eq!(block_on(image::verify(APP1, 0x6F_0000, &chip, reader(&data, 0x6F_0000))), Ok(data.len() as u32));
    let middle = data.len() / 2;
    data[middle] ^= 1;
    assert_eq!(block_on(image::verify(APP1, 0x6F_0000, &chip, reader(&data, 0x6F_0000))), Err(EspErr::IMAGE_INVALID));
}

#[test]
fn writes_checks_and_selects() {
    let _g = fake::start();
    let image = good_image();
    // Old content of the slot must not shine through.
    fake::flash::load(APP1, &[0; 8192]);
    let target = flash::next_update_partition().unwrap();
    assert_eq!(target.address, APP1);
    let mut writer = OtaWriter::new(target).unwrap();
    for part in image.chunks(77) {
        writer.write(part).unwrap();
    }
    writer.write(&[]).unwrap();
    assert_eq!(flash::boot_partition().unwrap().address, APP0);
    block_on(writer.finish()).unwrap();
    assert_eq!(flash::boot_partition().unwrap().address, APP1);
    assert_eq!(fake::flash::content(APP1, image.len() as u32), image);
}

#[test]
fn other_jobs_run_during_the_check() {
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
    static JOBS: AtomicU32 = AtomicU32::new(0);
    let _g = fake::start();
    let mut writer = OtaWriter::new(flash::next_update_partition().unwrap()).unwrap();
    writer.write(&good_image()).unwrap();
    fake::exec::spawn(async {
        loop {
            pm_hal::exec::on_worker(|| JOBS.fetch_add(1, Relaxed)).await;
        }
    });
    block_on(writer.finish()).unwrap();
    assert!(JOBS.load(Relaxed) >= 5, "{JOBS:?}");
}

#[test]
fn erases_each_sector_once_in_front_of_the_data() {
    let _g = fake::start();
    for chunk in [1000, 4095, 4096, 4097, 9000] {
        fake::flash::load(APP1, &[0x55; 40960]);
        let data: Vec<u8> = (0..20_000u32).map(|i| if i == 0 { image::MAGIC } else { i as u8 }).collect();
        let mut writer = OtaWriter::new(flash::next_update_partition().unwrap()).unwrap();
        for part in data.chunks(chunk) {
            writer.write(part).unwrap();
        }
        assert_eq!(fake::flash::content(APP1, 20_000), data);
        assert_eq!(fake::flash::content(APP1 + 20_000, 480), [0xff; 480]);
        assert_eq!(fake::flash::content(APP1 + 20_480, 100), [0x55; 100], "a later sector is not touched");
    }
}

#[test]
fn a_bad_image_never_boots() {
    let _g = fake::start();
    let slot = flash::next_update_partition().unwrap();
    assert_eq!(block_on(OtaWriter::new(slot).unwrap().finish()), Err(EspErr::INVALID_ARG));
    assert_eq!(OtaWriter::new(slot).unwrap().write(b"<html>"), Err(EspErr::OTA_VALIDATE_FAILED));
    let mut image = good_image();
    let last = image.len() - 1;
    image[last] ^= 1;
    let mut writer = OtaWriter::new(slot).unwrap();
    writer.write(&image).unwrap();
    assert_eq!(block_on(writer.finish()), Err(EspErr::OTA_VALIDATE_FAILED));
    // Aborted in the middle.
    let mut writer = OtaWriter::new(slot).unwrap();
    writer.write(&good_image()[..100]).unwrap();
    drop(writer);
    assert_eq!(flash::boot_partition().unwrap().address, APP0);
}

#[test]
fn refuses_the_running_slot_and_other_partitions() {
    let _g = fake::start();
    let running = flash::running_partition().unwrap();
    assert_eq!(OtaWriter::new(running).err(), Some(EspErr::OTA_PARTITION_CONFLICT));
    let data = flash::find(flash::TYPE_DATA, None, None).unwrap();
    assert_eq!(OtaWriter::new(data).err(), Some(EspErr::INVALID_ARG));
}

#[test]
fn flash_failure_at_any_step_keeps_a_bootable_selection() {
    let _g = fake::start();
    for ops in 0..8 {
        fake::flash::reset();
        fake::flash::fail_after(Some(ops));
        let mut writer = OtaWriter::new(flash::next_update_partition().unwrap()).unwrap();
        let result = writer.write(&good_image()).and_then(|()| block_on(writer.finish()));
        let boot = flash::boot_partition().unwrap().address;
        match result {
            Ok(()) => assert_eq!((ops >= 4, boot), (true, APP1)),
            Err(error) => assert_eq!((error, boot), (EspErr::FLASH_OP_FAIL, APP0)),
        }
    }
}
