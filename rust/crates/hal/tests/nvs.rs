//! Runs the scripts of `rust/tests/tools/nvs_ref/generate.py` and compares every answer with the original
//! ESP-IDF library: error code, value, number of flash operations and CRC32 of the whole partition. So both
//! libraries leave the same bytes in flash after every command, also after power losses and corruption.
use pm_hal::{Code, EspErr, EspResult, NvsType, NvsValue, RamFlash, nvs_flash::NvsFlash};
use std::sync::LazyLock;

const SIZE: usize = 0x5000;

fn crc32(data: &[u8]) -> u32 {
    static TABLE: LazyLock<[u32; 256]> = LazyLock::new(|| {
        std::array::from_fn(|i| (0..8).fold(i as u32, |c, _| (c >> 1) ^ if c & 1 != 0 { 0xEDB8_8320 } else { 0 }))
    });
    !data.iter().fold(!0, |crc, b| TABLE[(crc as u8 ^ b) as usize] ^ (crc >> 8))
}
fn pattern(len: usize, mut seed: u32, text: bool) -> Vec<u8> {
    let mut next = || {
        seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
        seed >> 16
    };
    (0..len).map(|_| if text { b'a' + (next() % 26) as u8 } else { next() as u8 }).collect()
}
fn nvs_type(name: &str) -> NvsType {
    use NvsType::*;
    let names = ["u8", "i8", "u16", "i16", "u32", "i32", "u64", "i64", "str", "blob"];
    [U8, I8, U16, I16, U32, I32, U64, I64, Str, Blob][names.iter().position(|n| *n == name).unwrap()]
}
fn value(t: NvsType, text: &str, seed: u32) -> NvsValue {
    match t {
        NvsType::U8 => NvsValue::U8(text.parse().unwrap()),
        NvsType::I8 => NvsValue::I8(text.parse().unwrap()),
        NvsType::U16 => NvsValue::U16(text.parse().unwrap()),
        NvsType::I16 => NvsValue::I16(text.parse().unwrap()),
        NvsType::U32 => NvsValue::U32(text.parse().unwrap()),
        NvsType::I32 => NvsValue::I32(text.parse().unwrap()),
        NvsType::U64 => NvsValue::U64(text.parse().unwrap()),
        NvsType::I64 => NvsValue::I64(text.parse().unwrap()),
        NvsType::Str => NvsValue::Str(String::from_utf8(pattern(text.parse().unwrap(), seed, true)).unwrap()),
        NvsType::Blob => NvsValue::Blob(pattern(text.parse().unwrap(), seed, false)),
    }
}
fn show(value: &NvsValue) -> String {
    match value {
        NvsValue::U8(v) => v.to_string(),
        NvsValue::I8(v) => v.to_string(),
        NvsValue::U16(v) => v.to_string(),
        NvsValue::I16(v) => v.to_string(),
        NvsValue::U32(v) => v.to_string(),
        NvsValue::I32(v) => v.to_string(),
        NvsValue::U64(v) => v.to_string(),
        NvsValue::I64(v) => v.to_string(),
        NvsValue::Str(v) => format!("{}:{:08x}", v.len() + 1, crc32(&[v.as_bytes(), &[0]].concat())),
        NvsValue::Blob(v) => format!("{}:{:08x}", v.len(), crc32(v)),
    }
}

fn run(nvs: &mut NvsFlash<RamFlash>, command: &str) -> String {
    let word: Vec<&str> = command.split_whitespace().collect();
    let mut out = "-".to_string();
    let result: EspResult = match word[0] {
        "blank" => {
            *nvs = NvsFlash::new(RamFlash::new(SIZE));
            Ok(())
        }
        "init" => nvs.init(),
        "erase" => nvs.erase(),
        "cut" => {
            nvs.flash.cut_after = Some(word[1].parse().unwrap());
            nvs.flash.cut_bytes = word[2].parse().unwrap();
            Ok(())
        }
        "reboot" => {
            nvs.deinit();
            nvs.flash.restore_power();
            nvs.init()
        }
        "poke" => {
            nvs.flash.data[word[1].parse::<usize>().unwrap()] = u8::from_str_radix(word[2], 16).unwrap();
            Ok(())
        }
        "set" => nvs.set(word[1], word[2], &value(nvs_type(word[3]), word[4], word[5].parse().unwrap())),
        "get" => nvs.get(word[1], word[2], nvs_type(word[3])).map(|v| out = show(&v)),
        "find" => nvs.find_key(word[1], word[2]).map(|t| {
            // nvs_type_t numbers. Every blob is reported as NVS_TYPE_BLOB.
            let codes = [0x01, 0x11, 0x02, 0x12, 0x04, 0x14, 0x08, 0x18, 0x21, 0x42];
            out = codes[t as usize].to_string();
        }),
        "del" => nvs.erase_key(word[1], word[2]),
        "delall" => nvs.erase_namespace(word[1]),
        "stats" => match nvs.stats() {
            Ok(s) => {
                let n = [s.used_entries, s.free_entries, s.available_entries, s.total_entries, s.namespace_count];
                out = n.map(|n| n.to_string()).join(",");
                Ok(())
            }
            Err(e) => {
                out = "0,0,0,0,0".into();
                Err(e)
            }
        },
        other => panic!("unknown command {other}"),
    };
    format!("{:x} {out} {} {:08x}", result.code(), nvs.flash.ops, crc32(&nvs.flash.data))
}

fn compare(scripts: &str) {
    let mut nvs = NvsFlash::new(RamFlash::new(SIZE));
    let mut history = Vec::new();
    for line in scripts.lines() {
        let (command, expected) = line.split_once(" => ").unwrap();
        if command == "blank" {
            history.clear();
        }
        history.push(command);
        let answer = run(&mut nvs, command);
        assert_eq!(answer, expected, "after {} commands:\n{}", history.len(), history.join("\n"));
    }
}

#[test]
fn same_answers_and_flash_content_as_esp_idf() {
    match std::env::var("NVS_SCRIPTS") {
        Ok(path) => compare(&std::fs::read_to_string(path).unwrap()),
        Err(_) => compare(include_str!("../../../tests/golden/nvs/scripts.txt")),
    }
}

/// Cuts the power at every flash operation of an update. Whatever other keys and namespaces hold stays.
///
/// A blob has one gap, which ESP-IDF 6.1.1 has too: when the index of the new blob is complete and the old index
/// not yet erased, the next start erases both. The scripts above prove that the port does the same.
#[test]
fn power_loss_during_an_update() {
    use NvsValue::*;
    let others = [
        ("nvs.net80211", "sta.pswd", Blob(pattern(65, 1, false))),
        ("nvs.net80211", "opmode", U8(2)),
        ("phy", "cal_data", Blob(pattern(1904, 2, false))),
        ("phy", "cal_version", U32(7)),
        ("nvs", "wifi_password", Str("secret".into())),
    ];
    let updates = [
        ("bl_level", U32(1), U32(2)),
        ("wifi_ssid", Str("old".into()), Str("a longer and newer one than before".into())),
        ("paired_devices", Blob(vec![1; 80]), Blob(vec![2; 80])),
        ("input_state", Blob(vec![1; 32]), Blob(vec![2; 32])),
        ("large", Blob(vec![1; 5000]), Blob(vec![2; 5000])),
    ];
    for (key, old, new) in updates {
        let mut start = NvsFlash::new(RamFlash::new(SIZE));
        start.init().unwrap();
        for (namespace, key, value) in &others {
            start.set(namespace, key, value).unwrap();
        }
        start.set("nvs", key, &old).unwrap();
        let image = start.flash.data.clone();
        let get = |nvs: &mut NvsFlash<RamFlash>, ns: &str, key: &str| {
            nvs.find_key(ns, key).and_then(|t| nvs.get(ns, key, t)).ok()
        };
        let (mut kept, mut lost, mut updated) = (0, 0, 0);
        'cuts: for ops in 0.. {
            for bytes in [0, 4, 16, 28, 32, 4096] {
                let mut nvs = NvsFlash::new(RamFlash::from_image(&image));
                nvs.init().unwrap();
                (nvs.flash.cut_after, nvs.flash.cut_bytes) = (Some(ops), bytes);
                let done = nvs.set("nvs", key, &new).is_ok();
                nvs.deinit();
                nvs.flash.restore_power();
                nvs.init().unwrap();
                match get(&mut nvs, "nvs", key) {
                    Some(value) if value == old => kept += 1,
                    Some(value) if value == new => updated += 1,
                    None if matches!(old, Blob(_)) => lost += 1,
                    other => panic!("{key}: {other:?} after {ops} operations"),
                }
                for (namespace, key, value) in &others {
                    assert_eq!(get(&mut nvs, namespace, key).as_ref(), Some(value), "{key}");
                }
                // NVS stays usable.
                nvs.set("nvs", key, &new).unwrap();
                assert_eq!(get(&mut nvs, "nvs", key), Some(new.clone()));
                if done {
                    break 'cuts;
                }
            }
        }
        assert!(kept > 0 && updated > 0);
        // The one gap: 5 lengths of one operation, and length 0 of the next.
        assert_eq!(lost, if matches!(old, Blob(_)) { 6 } else { 0 }, "{key}");
    }
}

#[test]
fn names_have_at_most_15_characters() {
    let mut nvs = NvsFlash::new(RamFlash::new(SIZE));
    nvs.init().unwrap();
    let value = NvsValue::U32(1);
    nvs.set("nvs", "123456789012345", &value).unwrap();
    assert_eq!(nvs.set("nvs", "settings_version", &value), Err(EspErr::NVS_KEY_TOO_LONG));
    assert_eq!(nvs.set("1234567890123456", "key", &value), Err(EspErr::NVS_KEY_TOO_LONG));
}
