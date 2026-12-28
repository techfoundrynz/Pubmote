//! `printf` for one value, with the output of picolibc 1.8.10: the C library of
//! the C++ firmware. Follows its `vfprintf.c`, `dtoa_ryu.c` and `dtox_engine.c`.
//!
//! The difference to other libraries: a float is printed with at most 17
//! digits, and never with more than its shortest exact-round-trip form has.
//! `%.20f` of 0.1 is `0.10000000000000000000`.
use core::{
    fmt::{self, Write},
    ops::Deref,
};

/// A value for [`format`].
#[derive(Clone, Copy)]
pub enum Value<'a> {
    Int(i32),
    Float(f64),
    Text(&'a [u8]),
    Pointer(usize),
}

/// Writes up to `out.len() - 1` bytes and a NUL, like `snprintf`, and returns the
/// length of the whole text.
pub fn snprintf(out: &mut [u8], format: &[u8], value: Value) -> usize {
    let mut sink = Sink { out, len: 0 };
    sink.format(format, value);
    let len = sink.len;
    if let Some(last) = sink.out.len().checked_sub(1) {
        sink.out[len.min(last)] = 0;
    }
    len
}

/// `snprintf` into a `char[N]`.
pub fn printf<const N: usize>(format: &str, value: Value) -> Text<N> {
    let mut text = Text::default();
    text.len = snprintf(&mut text.bytes, format.as_bytes(), value).min(N.saturating_sub(1));
    text
}

/// The text in a `char[N]`: at most `N - 1` bytes, and the rest is cut off. Needs no allocation.
#[derive(Clone, Copy)]
pub struct Text<const N: usize> {
    bytes: [u8; N],
    len: usize,
}
impl<const N: usize> Text<N> {
    /// `snprintf` with Rust's formatting, for integers and text.
    pub fn new(args: fmt::Arguments) -> Self {
        let mut text = Self::default();
        let _ = text.write_fmt(args);
        text
    }
}
impl<const N: usize> Default for Text<N> {
    fn default() -> Self {
        Text { bytes: [0; N], len: 0 }
    }
}
impl<const N: usize> Write for Text<N> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let count = s.len().min(N.saturating_sub(1) - self.len);
        self.bytes[self.len..self.len + count].copy_from_slice(&s.as_bytes()[..count]);
        self.len += count;
        Ok(())
    }
}
impl<const N: usize> Deref for Text<N> {
    type Target = str;
    /// Without a character that was cut in half.
    fn deref(&self) -> &str {
        let bytes = &self.bytes[..self.len];
        match core::str::from_utf8(bytes) {
            Ok(text) => text,
            Err(e) => core::str::from_utf8(&bytes[..e.valid_up_to()]).unwrap_or_default(),
        }
    }
}
impl<const N: usize> fmt::Display for Text<N> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self)
    }
}
impl<const N: usize> fmt::Debug for Text<N> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        fmt::Debug::fmt(&**self, f)
    }
}

struct Sink<'a> {
    out: &'a mut [u8],
    len: usize,
}

#[derive(Default)]
struct Spec {
    zero_fill: bool,
    plus: bool,
    space: bool,
    left: bool,
    alternate: bool,
    width: usize,
    precision: Option<usize>,
}

/// The most digits of an `f64` that are ever printed.
const MAX_DIGITS: usize = 17;
/// Digits of a hexadecimal float, with the one before the point.
const HEX_DIGITS: usize = 14;

enum Class {
    Finite,
    Infinite,
    Nan,
}
struct Digits {
    class: Class,
    minus: bool,
    digits: [u8; MAX_DIGITS],
    len: usize,
    /// Exponent of the first digit.
    exponent: i32,
}

impl Sink<'_> {
    fn put(&mut self, byte: u8) {
        if let Some(slot) = self.out.get_mut(self.len) {
            *slot = byte;
        }
        self.len += 1;
    }
    fn fill(&mut self, byte: u8, count: usize) {
        for _ in 0..count {
            self.put(byte);
        }
    }

    fn format(&mut self, format: &[u8], value: Value) {
        let mut rest = format.iter().copied().take_while(|b| *b != 0).peekable();
        while let Some(c) = rest.next() {
            if c != b'%' {
                self.put(c);
                continue;
            }
            if rest.next_if_eq(&b'%').is_some() {
                self.put(b'%');
                continue;
            }
            let mut spec = Spec::default();
            while let Some(flag) = rest.next_if(|c| b"0+ -#'".contains(c)) {
                match flag {
                    b'0' => spec.zero_fill = true,
                    b'+' => spec.plus = true,
                    b' ' => spec.space = true,
                    b'-' => spec.left = true,
                    b'#' => spec.alternate = true,
                    _ => {}
                }
            }
            let mut number = || {
                let mut n = 0;
                while let Some(d) = rest.next_if(u8::is_ascii_digit) {
                    n = n * 10 + usize::from(d - b'0');
                }
                n
            };
            spec.width = number();
            if rest.next_if_eq(&b'.').is_some() {
                let mut n = 0;
                while let Some(d) = rest.next_if(u8::is_ascii_digit) {
                    n = n * 10 + usize::from(d - b'0');
                }
                spec.precision = Some(n);
            }
            let Some(kind) = rest.next() else { return };
            self.convert(spec, kind, value);
        }
    }

    fn convert(&mut self, spec: Spec, kind: u8, value: Value) {
        match (kind.to_ascii_lowercase(), value) {
            (b'a' | b'e' | b'f' | b'g', Value::Float(v)) => self.float(spec, kind, v),
            (b'c', Value::Int(v)) => self.text(spec.width, spec.left, &[v as u8]),
            (b's', Value::Text(v)) => {
                let len = v.len().min(spec.precision.unwrap_or(usize::MAX));
                self.text(spec.width, spec.left, &v[..len]);
            }
            (b'd' | b'i' | b'u' | b'o' | b'x' | b'p', Value::Int(v)) => {
                self.integer(spec, kind, v.into(), v as u32 as u64)
            }
            (b'p', Value::Pointer(v)) => self.integer(spec, kind, 0, v as u64),
            _ => {
                self.put(b'%');
                self.put(kind);
            }
        }
    }

    fn text(&mut self, width: usize, left: bool, text: &[u8]) {
        let pad = width.saturating_sub(text.len());
        if !left {
            self.fill(b' ', pad);
        }
        text.iter().for_each(|b| self.put(*b));
        if left {
            self.fill(b' ', pad);
        }
    }

    fn integer(&mut self, mut spec: Spec, kind: u8, signed: i64, unsigned: u64) {
        let is_signed = matches!(kind, b'd' | b'i');
        let minus = is_signed && signed < 0;
        let mut rest = if is_signed { signed.unsigned_abs() } else { unsigned };
        let (base, letters) = match kind {
            b'o' => (8, b'a'),
            b'x' | b'p' => (16, b'a'),
            b'X' => (16, b'A'),
            _ => (10, b'a'),
        };
        spec.alternate = (spec.alternate || kind == b'p') && base != 10 && rest != 0;
        if !is_signed {
            (spec.plus, spec.space) = (false, false);
        }
        let mut digits = [0; 22];
        let mut count = 0;
        if !(rest == 0 && spec.precision == Some(0)) {
            loop {
                let d = (rest % base) as u8;
                digits[count] = if d < 10 { b'0' + d } else { letters + d - 10 };
                count += 1;
                rest /= base;
                if rest == 0 {
                    break;
                }
            }
        }
        let mut zeros = 0;
        if let Some(precision) = spec.precision {
            spec.zero_fill = false; // Ignored with a precision.
            if count < precision {
                zeros = precision - count;
                // The zeros already mark the number as octal.
                spec.alternate &= base != 8;
            }
        }
        let sign = if minus {
            Some(b'-')
        } else if spec.plus {
            Some(b'+')
        } else {
            spec.space.then_some(b' ')
        };
        let prefix = if spec.alternate { if base == 8 { 1 } else { 2 } } else { usize::from(sign.is_some()) };
        let pad = spec.width.saturating_sub(count + zeros + prefix);
        if !spec.left {
            if spec.zero_fill {
                zeros += pad;
            } else {
                self.fill(b' ', pad);
            }
        }
        if spec.alternate {
            self.put(b'0');
            if base == 16 {
                self.put(if kind == b'p' { b'x' } else { kind });
            }
        } else if let Some(sign) = sign {
            self.put(sign);
        }
        self.fill(b'0', zeros);
        digits[..count].iter().rev().for_each(|d| self.put(*d));
        if spec.left {
            self.fill(b' ', pad);
        }
    }

    fn float(&mut self, spec: Spec, kind: u8, value: f64) {
        let upper = kind.is_ascii_uppercase();
        let case = |c: u8| if upper { c.to_ascii_uppercase() } else { c };
        let (mut fixed, mut exponential, mut hex) = (false, false, false);
        // Digits after the point, or for 'g' all digits, until fixed below.
        let mut precision = spec.precision.unwrap_or(6);
        let mut d;
        match kind.to_ascii_lowercase() {
            b'a' => {
                (exponential, hex) = (true, true);
                d = hex_digits(value, spec.precision, upper);
                if spec.precision.is_none_or(|p| p <= d.len) {
                    precision = d.len.max(1) - 1;
                }
            }
            b'e' => {
                exponential = true;
                d = decimal_digits(value, Limit::Digits((precision + 1).min(MAX_DIGITS)));
            }
            b'f' => {
                fixed = true;
                d = decimal_digits(value, Limit::Decimals(precision));
            }
            _ => d = decimal_digits(value, Limit::Digits(precision.clamp(1, MAX_DIGITS))),
        }
        let sign = if d.minus {
            Some(b'-')
        } else if spec.plus {
            Some(b'+')
        } else {
            spec.space.then_some(b' ')
        };
        let sign_len = usize::from(sign.is_some());
        let name = match d.class {
            Class::Finite => None,
            Class::Infinite => Some(b"inf"),
            Class::Nan => Some(b"nan"),
        };
        if let Some(name) = name {
            let pad = spec.width.saturating_sub(3 + sign_len);
            if !spec.left {
                self.fill(b' ', pad);
            }
            sign.into_iter().chain(name.iter().map(|c| case(*c))).for_each(|c| self.put(c));
            if spec.left {
                self.fill(b' ', pad);
            }
            return;
        }
        if !fixed && !exponential {
            precision = precision.max(1);
            while d.len > 0 && d.digits[d.len - 1] == b'0' {
                d.len -= 1;
            }
            let requested = precision as i32;
            if !spec.alternate {
                precision = d.len;
            }
            fixed = (-4..requested).contains(&d.exponent);
            let shown = if fixed { d.exponent + 1 } else { 1 };
            precision = (precision as i32 - shown).max(0) as usize;
        }
        let mut exponent_digits = if hex { 1 } else { 2 };
        for (limit, digits) in [(9, 2), (99, 3), (999, 4)] {
            if d.exponent.unsigned_abs() > limit {
                exponent_digits = digits;
            }
        }
        let mut len =
            if fixed { d.exponent.max(0) as usize + 1 } else { 3 + exponent_digits + if hex { 2 } else { 0 } };
        len += sign_len + if precision > 0 { precision + 1 } else { usize::from(spec.alternate) };
        let pad = spec.width.saturating_sub(len);
        if !spec.left && !spec.zero_fill {
            self.fill(b' ', pad);
        }
        if let Some(sign) = sign {
            self.put(sign);
        }
        if hex {
            self.put(b'0');
            self.put(case(b'x'));
        }
        if !spec.left && spec.zero_fill {
            self.fill(b'0', pad);
        }
        let digit = |index: i32| usize::try_from(index).ok().filter(|i| *i < d.len).map_or(b'0', |i| d.digits[i]);
        // Position of the first and the last printed digit relative to digit 0.
        let first = if fixed { d.exponent.min(0) } else { 0 };
        let whole = if fixed { d.exponent.max(0) } else { 0 };
        for i in 0..=whole {
            self.put(digit(first + i));
        }
        if precision > 0 || spec.alternate {
            self.put(b'.');
        }
        for i in 0..precision as i32 {
            self.put(digit(first + whole + 1 + i));
        }
        if !fixed {
            self.put(case(if hex { b'p' } else { b'e' }));
            self.put(if d.exponent < 0 { b'-' } else { b'+' });
            for place in (0..exponent_digits as u32).rev() {
                self.put(b'0' + (d.exponent.unsigned_abs() / 10u32.pow(place) % 10) as u8);
            }
        }
        if spec.left {
            self.fill(b' ', pad);
        }
    }
}

fn special(value: f64) -> Digits {
    let class = if value.is_nan() {
        Class::Nan
    } else if value.is_infinite() {
        Class::Infinite
    } else {
        Class::Finite
    };
    Digits { class, minus: value.is_sign_negative(), digits: [b'0'; MAX_DIGITS], len: 1, exponent: 0 }
}

#[derive(Clone, Copy)]
enum Limit {
    /// Significant digits.
    Digits(usize),
    /// Digits after the decimal point, and at most 17 in all.
    Decimals(usize),
}

/// Enough for the longest number written below: `-d.<17 digits>e-324`.
struct Small {
    text: [u8; 32],
    len: usize,
}
impl Write for Small {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let end = self.len + s.len();
        self.text.get_mut(self.len..end).ok_or(fmt::Error)?.copy_from_slice(s.as_bytes());
        self.len = end;
        Ok(())
    }
}
impl Digits {
    /// Takes digits and exponent from Rust's `d.ddde-x` form.
    fn parse(&mut self, args: fmt::Arguments) {
        let mut text = Small { text: [0; 32], len: 0 };
        let _ = text.write_fmt(args);
        let text = core::str::from_utf8(&text.text[..text.len]).unwrap_or("0e0");
        let (digits, exponent) = text.split_once('e').unwrap_or((text, "0"));
        self.len = 0;
        for d in digits.bytes().filter(u8::is_ascii_digit).take(MAX_DIGITS) {
            self.digits[self.len] = d;
            self.len += 1;
        }
        self.exponent = exponent.parse().unwrap_or(0);
    }
}

/// `__dtoa_engine`: the shortest form if it fits, else rounded half to even.
fn decimal_digits(value: f64, limit: Limit) -> Digits {
    let mut d = special(value);
    if !matches!(d.class, Class::Finite) || value == 0.0 {
        return d;
    }
    let value = value.abs();
    d.parse(format_args!("{value:e}"));
    let allowed = match limit {
        Limit::Digits(n) => n as i32,
        Limit::Decimals(n) => (n as i32 + d.exponent + 1).min(MAX_DIGITS as i32),
    };
    if d.len as i32 <= allowed {
        // Two shortest forms can be equally close; picolibc takes the even one. For a
        // power of two the closest text of this length may be another number.
        if d.digits[d.len - 1] % 2 == 1 && value.to_bits() << 12 != 0 {
            d.parse(format_args!("{value:.*e}", d.len - 1));
        }
        return d;
    }
    if allowed >= 1 {
        d.parse(format_args!("{value:.*e}", allowed as usize - 1));
        return d;
    }
    // No digit is left: the result is 0 or one unit in the last place.
    let Limit::Decimals(decimals) = limit else { return d };
    struct NotZero(bool);
    impl Write for NotZero {
        fn write_str(&mut self, s: &str) -> fmt::Result {
            self.0 |= s.bytes().any(|c| (b'1'..=b'9').contains(&c));
            Ok(())
        }
    }
    let mut up = NotZero(false);
    let _ = write!(up, "{value:.decimals$}");
    d.digits[0] = if up.0 { b'1' } else { b'0' };
    (d.len, d.exponent) = if up.0 { (1, -(decimals as i32)) } else { (1, 0) };
    d
}

/// `__dtox_engine`, with its rounding: it also rounds up from below the half
/// when the last kept digit is odd.
fn hex_digits(value: f64, precision: Option<usize>, upper: bool) -> Digits {
    let mut d = special(value);
    if !matches!(d.class, Class::Finite) {
        return d;
    }
    let bits = value.to_bits();
    let mut exponent = (bits >> 52 & 0x7ff) as i32;
    let mut mantissa = bits & 0xf_ffff_ffff_ffff;
    if mantissa != 0 || exponent != 0 {
        if exponent == 0 {
            exponent = 1;
        } else {
            mantissa |= 1 << 52;
        }
        exponent -= 1023;
    }
    d.exponent = exponent;
    let mut last = precision.unwrap_or(0).min(HEX_DIGITS - 1);
    if precision.is_some() && last < HEX_DIGITS - 1 {
        let dropped = (HEX_DIGITS - 1 - last) * 4;
        let half = 1u64 << (dropped - 1);
        let mask = !((half << 1) - 1);
        if mantissa & !mask > half || mantissa >> dropped & 1 != 0 {
            mantissa += half;
        }
        mantissa &= mask;
    }
    for index in (0..HEX_DIGITS).rev() {
        let digit = (mantissa & 15) as u8;
        mantissa >>= 4;
        if digit == 0 && index > last {
            continue;
        }
        d.digits[index] = match digit {
            0..10 => b'0' + digit,
            _ if upper => b'A' + digit - 10,
            _ => b'a' + digit - 10,
        };
        last = last.max(index);
    }
    d.len = last + 1;
    d
}
