//! Compares `cformat` with recorded results of the C library of the C++ firmware
//! (`firmware/tests/tools/picolibc`).
use pm_core::cformat::{Text, Value, printf, snprintf};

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
    let (format, rest) =
        if line.len() > 4 { (format!("{}|", line[1]), &line[3..]) } else { (line[1].into(), &line[2..]) };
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
fn fixed_texts_cut_like_snprintf() {
    assert_eq!(&*printf::<6>("%.3f", Value::Float(123.4567)), "123.4");
    assert_eq!(&*Text::<4>::new(format_args!("{}%", 1234)), "123");
    assert_eq!(&*Text::<32>::new(format_args!("{}|{}", printf::<8>("%.0fC", Value::Float(21.5)), 7)), "22C|7");
    assert_eq!(&*Text::<3>::new(format_args!("a\u{e9}")), "a");
    assert_eq!(&*Text::<0>::new(format_args!("a")), "");
}
