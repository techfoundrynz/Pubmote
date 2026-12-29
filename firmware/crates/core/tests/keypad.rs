//! Typing, deleting and the length limit of the multi-tap editor.
use pm_core::keypad::Keypad;

#[test]
fn multi_tap_modes_and_delete() {
    let mut a = Keypad::new();
    a.reset("", 32);
    a.press(0, 100);
    a.press(0, 300);
    assert_eq!(a.value(), "b");
    a.press(0, 1300);
    assert_eq!(a.value(), "ba"); // expiry commits, including the exact boundary
    a.press(1, 1400);
    assert_eq!(a.value(), "bad");
    a.press(9, 1600);
    a.press(0, 1700);
    assert_eq!((a.value(), a.label(0).as_str()), ("badA", "ABC"));
    a.press(10, 1800);
    a.press(10, 1900);
    assert_eq!(a.value(), "badA  "); // every space tap inserts a space
    a.press(11, 2000);
    assert_eq!(a.value(), "badA ");
    a.press(11, 2010);
    assert_eq!(a.value(), "badA");
    a.next_mode();
    a.press(1, 2100);
    a.press(1, 2200);
    assert_eq!(a.value(), "badA22"); // numbers never multi-tap
    a.next_mode();
    for ms in [2300, 2400, 2500] {
        a.press(1, ms);
    }
    assert_eq!(a.value(), "badA22#");
    a.next_mode();
    assert_eq!((a.current_mode(), a.label(0).as_str()), (0, "ABC"));
}

#[test]
fn labels_offer_every_character() {
    let mut a = Keypad::new();
    a.reset("", 32);
    let labels = |a: &Keypad, keys: core::ops::Range<i32>| keys.map(|k| a.label(k)).collect::<String>();
    assert_eq!(labels(&a, 0..9), "abcdefghijklmnopqrstuvwxyz");
    assert_eq!(a.label(10), "Space");
    a.next_mode();
    assert_eq!((a.label(0).as_str(), a.label(10).as_str()), ("1", "0"));
    a.next_mode();
    let symbols = labels(&a, 0..10);
    assert!(!symbols.chars().any(|c| c.is_ascii_alphanumeric()));
    for c in ('!'..='~').filter(char::is_ascii_punctuation) {
        assert!(symbols.contains(c), "{c}");
    }
    assert_eq!(a.label(10), "Space");
    assert!(a.label(-1).is_empty() && a.label(12).is_empty());
}

#[test]
fn limits_and_utf8() {
    let (mut a, mut b) = (Keypad::new(), Keypad::new());
    a.reset("x", 2);
    a.press(0, 100);
    a.press(0, 200);
    assert_eq!(a.value(), "xb"); // cycling remains available at capacity
    a.press(1, 300);
    a.press(0, 400);
    assert_eq!(a.value(), "xb"); // overflow cannot replace an earlier character
    b.reset("", 64);
    b.press(0, 100);
    assert_eq!((b.value(), a.value()), ("a", "xb")); // no shared editor state
    b.reset("\u{e9}", 32);
    b.press(11, 200);
    assert!(b.value().is_empty()); // delete a complete UTF-8 character
    b.press(11, 300);
    assert!(b.value().is_empty());
    b.reset("\u{e9}", 1);
    assert!(b.value().is_empty()); // byte limits do not split an existing UTF-8 sequence
    b.reset(&"a".repeat(64), 64);
    b.press(1, 400);
    assert_eq!(b.value().len(), 64);
    b.reset("", 32);
    assert!(b.current_mode() == 0 && !b.is_uppercase() && b.value().is_empty());
    b.press(12, 500);
    b.press(-1, 500);
    assert!(b.value().is_empty());
}
