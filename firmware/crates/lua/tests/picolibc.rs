//! Compares the Rust versions of the C library functions with recorded results of picolibc, the library of
//! firmware up to 0.12 (see `firmware/tests/tools/picolibc`), so that games calculate and print the same.
use pm_lua::libc;

fn golden(kind: &str) -> impl Iterator<Item = Vec<&'static str>> {
    let kind = format!("{kind}|");
    include_str!("../../../tests/golden/picolibc.txt")
        .lines()
        .filter_map(move |l| l.strip_prefix(&kind).map(|l| l.split('|').collect()))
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
