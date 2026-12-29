//! Runs the scripts of `firmware/tests/tools/nvs_ref/generate.py` and compares every answer with the original
//! ESP-IDF library: error code, value, number of flash operations and CRC32 of the whole partition. So both
//! libraries leave the same bytes in flash after every command, also after power losses and corruption.
//! One correction is on purpose: ESP-IDF loses a blob when the power fails between its new data and its new index.
use pm_hal::{Code, EspErr, EspResult, NvsType, NvsValue, RamFlash, nvs_flash::NvsFlash};
use std::sync::LazyLock;

const SIZE: usize = 0x5000;
/// Scripts in which the correction changes the answers.
const CORRECTED: usize = 2;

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

/// Returns how many scripts have the answers of the corrected library.
fn compare(scripts: &str) -> usize {
    let mut nvs = NvsFlash::new(RamFlash::new(SIZE));
    let (mut history, mut corrected) = (Vec::new(), 0);
    for line in scripts.lines() {
        if line == "# fixed" {
            corrected += 1;
            continue;
        }
        let (command, expected) = line.split_once(" => ").unwrap();
        if command == "blank" {
            history.clear();
        }
        history.push(command);
        let answer = run(&mut nvs, command);
        assert_eq!(answer, expected, "after {} commands:\n{}", history.len(), history.join("\n"));
    }
    corrected
}

#[test]
fn same_answers_and_flash_content_as_esp_idf() {
    match std::env::var("NVS_SCRIPTS") {
        Ok(path) => _ = compare(&std::fs::read_to_string(path).unwrap()),
        Err(_) => assert_eq!(compare(include_str!("../../../tests/golden/nvs/scripts.txt")), CORRECTED),
    }
}

fn read(nvs: &mut NvsFlash<RamFlash>, ns: &str, key: &str) -> Option<NvsValue> {
    nvs.find_key(ns, key).and_then(|t| nvs.get(ns, key, t)).ok()
}
fn started(image: &[u8]) -> NvsFlash<RamFlash> {
    let mut nvs = NvsFlash::new(RamFlash::from_image(image));
    nvs.init().unwrap();
    nvs
}

/// One update of a value, and everything that has to survive it.
struct Update {
    image: Vec<u8>,
    others: Vec<(&'static str, &'static str, NvsValue)>,
    key: &'static str,
    old: NvsValue,
    new: NvsValue,
}
#[derive(Default)]
struct Seen {
    old: usize,
    new: usize,
}
impl Update {
    /// `fill` numbers are written first, so the update starts at another place of the page.
    /// `rounds` earlier updates change which of its two versions a blob has.
    fn prepare(key: &'static str, old: NvsValue, new: NvsValue, fill: u32, rounds: usize) -> Self {
        use NvsValue::*;
        let others = vec![
            ("nvs.net80211", "sta.pswd", Blob(pattern(65, 1, false))),
            ("nvs.net80211", "opmode", U8(2)),
            ("phy", "cal_data", Blob(pattern(1904, 2, false))),
            ("phy", "cal_version", U32(7)),
            ("nvs", "wifi_password", Str("secret".into())),
        ];
        let mut nvs = started(&[0xFF; SIZE]);
        for (namespace, key, value) in &others {
            nvs.set(namespace, key, value).unwrap();
        }
        for _ in 0..rounds {
            nvs.set("nvs", key, &new).unwrap();
            nvs.set("nvs", key, &old).unwrap();
            nvs.set("nvs", key, &new).unwrap();
        }
        nvs.set("nvs", key, &old).unwrap();
        for n in 0..fill {
            nvs.set("nvs", "fill", &U32(n)).unwrap();
        }
        Update { image: nvs.flash.data.clone(), others, key, old, new }
    }
    /// Cuts the power at write number `ops`, of which `bytes` still reach the flash.
    /// Returns the flash and whether the update was complete before.
    fn cut(&self, ops: usize, bytes: usize) -> (Vec<u8>, bool) {
        let mut nvs = started(&self.image);
        (nvs.flash.cut_after, nvs.flash.cut_bytes) = (Some(ops as _), bytes);
        let done = nvs.set("nvs", self.key, &self.new).is_ok();
        (nvs.flash.data.clone(), done)
    }
    /// The next start: the old or the new value is there, and all others.
    fn check(&self, image: &[u8], seen: &mut Seen, place: &str) {
        let mut nvs = started(image);
        match read(&mut nvs, "nvs", self.key) {
            Some(value) if value == self.old => seen.old += 1,
            Some(value) if value == self.new => seen.new += 1,
            other => panic!("{}: {other:?} {place}", self.key),
        }
        for (namespace, key, value) in &self.others {
            assert_eq!(read(&mut nvs, namespace, key).as_ref(), Some(value), "{key} {place}");
        }
        // NVS stays usable.
        nvs.set("nvs", self.key, &self.new).unwrap();
        assert_eq!(read(&mut nvs, "nvs", self.key).as_ref(), Some(&self.new));
        let mut nvs = started(&nvs.flash.data);
        assert_eq!(read(&mut nvs, "nvs", self.key).as_ref(), Some(&self.new));
    }
    fn check_all_cuts(&self, lengths: &[usize]) {
        let mut seen = Seen::default();
        for ops in 0.. {
            let mut done = false;
            for &bytes in lengths {
                let (image, complete) = self.cut(ops, bytes);
                done = complete;
                self.check(&image, &mut seen, &format!("after {ops} operations and {bytes} bytes"));
            }
            if done {
                break;
            }
        }
        assert!(seen.old > 0 && seen.new > 0);
    }
}
fn updates() -> Vec<(&'static str, NvsValue, NvsValue)> {
    use NvsValue::*;
    let blob = |len| (Blob(pattern(len, 3, false)), Blob(pattern(len, 4, false)));
    let mut all = vec![
        ("bl_level", U32(1), U32(2)),
        ("wifi_ssid", Str("old".into()), Str("a longer and newer one than before".into())),
        ("shorter", Blob(vec![1; 80]), Blob(vec![2; 33])),
    ];
    for (key, len) in [("input_state", 32), ("paired_devices", 80), ("charge_profile", 200), ("large", 5000)] {
        let (old, new) = blob(len);
        all.push((key, old, new));
    }
    all
}

/// Cuts the power at every flash operation of an update, with the update at every place of a page. The next start
/// finds the old or the new value, and all other keys and namespaces.
#[test]
fn power_loss_during_an_update_keeps_the_old_or_the_new_value() {
    for (key, old, new) in updates() {
        for rounds in 0..2 {
            for fill in 0..126 {
                let lengths: &[usize] = if fill == 0 { &[0, 1, 4, 16, 28, 31, 32, 64, 4096] } else { &[0, 32] };
                Update::prepare(key, old.clone(), new.clone(), fill, rounds).check_all_cuts(lengths);
            }
        }
    }
}

/// The power also fails while the next start repairs the partition, at every flash operation of that repair.
#[test]
fn power_loss_during_the_repair_keeps_the_old_or_the_new_value() {
    for (key, old, new) in updates() {
        for fill in [0, 40, 60, 80, 90, 95, 100, 105, 110, 115, 120] {
            let update = Update::prepare(key, old.clone(), new.clone(), fill, 0);
            let mut seen = Seen::default();
            for ops in 0.. {
                let (image, done) = update.cut(ops, 32);
                for repair_ops in 0.. {
                    let mut nvs = NvsFlash::new(RamFlash::from_image(&image));
                    (nvs.flash.cut_after, nvs.flash.cut_bytes) = (Some(repair_ops), 4);
                    let repaired = nvs.init().is_ok() && nvs.flash.ops <= repair_ops as _;
                    update.check(&nvs.flash.data, &mut seen, &format!("after {ops} and {repair_ops} operations"));
                    if repaired {
                        break;
                    }
                }
                if done {
                    break;
                }
            }
            assert!(seen.old > 0 && seen.new > 0);
        }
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
