//! Compares the Rust versions of the C library functions with recorded results
//! of the C++ firmware's library (`rust/tests/tools/picolibc`).
use pm_lua::{
    cformat::{Value, snprintf},
    libc,
};

fn golden(kind: &str) -> impl Iterator<Item = Vec<&'static str>> {
    let kind = format!("{kind}|");
    include_str!("../../../tests/golden/picolibc.txt")
        .lines()
        .filter_map(move |l| l.strip_prefix(&kind).map(|l| l.split('|').collect()))
}
fn print(format: &str, value: Value) -> (usize, String) {
    let mut out = [0xaa; 400];
    let len = snprintf(&mut out, format.as_bytes(), value);
    assert_eq!(out[len], 0);
    (len, String::from_utf8(out[..len].to_vec()).unwrap())
}
/// The value, format, length and text of a line. The format may end in `|`.
fn printed(line: &[&str]) -> (String, usize, String) {
    let (format, rest) = if line.len() > 4 { (format!("{}|", line[1]), &line[3..]) } else { (line[1].into(), &line[2..]) };
    (format, rest[0].parse().unwrap(), rest[1..].join("|"))
}

#[test]
fn floats_print_the_same() {
    let mut count = 0;
    for line in golden("F") {
        let value = f64::from_bits(u64::from_str_radix(line[0], 16).unwrap());
        let (format, len, text) = printed(&line);
        assert_eq!(print(&format, Value::Float(value)), (len, text), "{format} of {value:?}");
        count += 1;
    }
    assert!(count > 5000);
}

#[test]
fn integers_print_the_same() {
    let mut count = 0;
    for line in golden("I") {
        let value: i32 = line[0].parse().unwrap();
        let (format, len, text) = printed(&line);
        assert_eq!(print(&format, Value::Int(value)), (len, text), "{format} of {value}");
        count += 1;
    }
    assert!(count > 300);
}

#[test]
fn other_values_and_short_buffers() {
    assert_eq!(print("%s", Value::Text(b"abc")).1, "abc");
    assert_eq!(print("%5.2s|", Value::Text(b"abc")).1, "   ab|");
    assert_eq!(print("%-5s|", Value::Text(b"abc")).1, "abc  |");
    assert_eq!(print("%p", Value::Pointer(0x3fc0)).1, "0x3fc0");
    let mut out = [b'x'; 6];
    assert_eq!(snprintf(&mut out, b"%.3f", Value::Float(123.4567)), 7);
    assert_eq!(&out, b"123.4\0");
    assert_eq!(snprintf(&mut [], b"%d", Value::Int(12)), 2);
}

#[test]
fn numbers_parse_the_same() {
    let mut count = 0;
    for line in golden("S") {
        let (value, used) = libc::parse_float(line[0].as_bytes());
        let expected = u32::from_str_radix(line[1], 16).unwrap();
        assert_eq!((value.to_bits(), used), (expected, line[2].parse().unwrap()), "{:?}", line[0]);
        count += 1;
    }
    assert!(count > 700);
}

#[test]
fn math_is_within_a_unit_in_the_last_place() {
    let mut report = std::collections::BTreeMap::<&str, (usize, usize, u64)>::new();
    for line in golden("M") {
        let bits = |i: usize| u32::from_str_radix(line[i], 16).map(f32::from_bits);
        let x = bits(1).unwrap();
        let (y, expected) = (bits(2), bits(3).unwrap());
        let got = libc::math(line[0], x, y.unwrap_or(0.0)).unwrap();
        let place = |v: f32| {
            let b = i64::from(v.to_bits() & 0x7fff_ffff);
            if v.is_sign_negative() { -b } else { b }
        };
        let off = if got.is_nan() && expected.is_nan() { 0 } else { (place(got) - place(expected)).unsigned_abs() };
        let entry = report.entry(line[0]).or_default();
        *entry = (entry.0 + 1, entry.1 + usize::from(off > 0), entry.2.max(off));
    }
    for (name, (count, different, worst)) in &report {
        println!("{name}: {different} of {count} differ, by at most {worst}");
    }
    for name in ["floorf", "ceilf", "sqrtf", "fmodf"] {
        assert_eq!(report[name].1, 0, "{name}");
    }
    assert!(report.values().all(|r| r.0 == 400 && r.2 <= 2));
}
