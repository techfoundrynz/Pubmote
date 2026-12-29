//! The C library functions Lua needs, under `pm_` names (see `c/pm_libc.h`).
//! Only the "C" locale exists.
use core::ffi::{CStr, c_char, c_int, c_void};
use pm_core::cformat::{Value, snprintf};

/// Only for code that is never called (file loading).
#[unsafe(no_mangle)]
static mut pm_errno: c_int = 0;

/// # Safety
/// `text` is a NUL-terminated string that outlives the result.
unsafe fn bytes<'a>(text: *const c_char) -> &'a [u8] {
    // SAFETY: promised by the caller.
    unsafe { CStr::from_ptr(text) }.to_bytes()
}

/// # Safety
/// `out` has room for `size` bytes and `format` is NUL-terminated.
unsafe fn print(out: *mut c_char, size: usize, format: *const c_char, value: Value) -> c_int {
    // SAFETY: promised by the caller; Lua never passes overlapping buffers.
    let (out, format) = unsafe { (core::slice::from_raw_parts_mut(out.cast::<u8>(), size), bytes(format)) };
    snprintf(out, format, value) as c_int
}
#[unsafe(no_mangle)]
unsafe extern "C" fn pm_format_int(out: *mut c_char, size: usize, format: *const c_char, value: c_int) -> c_int {
    // SAFETY: the arguments of `snprintf`.
    unsafe { print(out, size, format, Value::Int(value)) }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn pm_format_float(out: *mut c_char, size: usize, format: *const c_char, value: f64) -> c_int {
    // SAFETY: the arguments of `snprintf`.
    unsafe { print(out, size, format, Value::Float(value)) }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn pm_format_text(
    out: *mut c_char,
    size: usize,
    format: *const c_char,
    value: *const c_char,
) -> c_int {
    // SAFETY: the arguments of `snprintf`.
    unsafe { print(out, size, format, Value::Text(bytes(value))) }
}
/// `%p`, or `%s` with "(null)" from `string.format`.
#[unsafe(no_mangle)]
unsafe extern "C" fn pm_format_pointer(
    out: *mut c_char,
    size: usize,
    format: *const c_char,
    value: *const c_void,
) -> c_int {
    // SAFETY: the arguments of `snprintf`. Lua passes a string for `%s`.
    unsafe {
        let value =
            if bytes(format).ends_with(b"s") { Value::Text(bytes(value.cast())) } else { Value::Pointer(value.addr()) };
        print(out, size, format, value)
    }
}

/// Parses like picolibc's `strtof`: decimals keep 9 digits and one rounding.
/// Returns the value and the number of bytes used (0: no number).
pub fn parse_float(text: &[u8]) -> (f32, usize) {
    let at = |i: usize| text.get(i).copied().unwrap_or(0);
    let mut pos = text.iter().take_while(|c| is_space(**c)).count();
    let minus = at(pos) == b'-';
    if matches!(at(pos), b'-' | b'+') {
        pos += 1;
    }
    let signed = |v: f32| if minus { -v } else { v };
    let word = |pos: usize, word: &[u8]| text.get(pos..pos + word.len()).is_some_and(|t| t.eq_ignore_ascii_case(word));
    if word(pos, b"nan") {
        return (signed(f32::NAN), pos + 3);
    }
    if word(pos, b"inf") {
        return (signed(f32::INFINITY), pos + if word(pos, b"infinity") { 8 } else { 3 });
    }
    let mut hex = false;
    let (mut mantissa, mut digits, mut exponent) = (0u32, 0, 0i32);
    // What follows the kept digits: 0 nothing, 1 below, 2 equal, 3 above half.
    let mut dropped = 0;
    let (mut any, mut point, mut full) = (false, false, false);
    loop {
        let c = at(pos);
        let base = if hex { 16 } else { 10 };
        if c == b'.' && !point {
            point = true;
        } else if c | 32 == b'x' && any && mantissa == 0 {
            // Any zero may start a hexadecimal number, also "0.x8".
            hex = true;
        } else if let Some(mut d) = (c as char).to_digit(base) {
            any = true;
            if !full && digits >= if hex { 8 } else { 9 } {
                full = true;
                if !hex && d >= 5 {
                    dropped = 2;
                    if d == 5 {
                        d = 0;
                    }
                }
            }
            if full {
                dropped |= u32::from(d != 0);
                exponent += i32::from(!point);
            } else {
                exponent -= i32::from(point);
                mantissa = mantissa * base + d;
                digits += i32::from(mantissa != 0);
            }
        } else {
            break;
        }
        pos += 1;
    }
    if !any {
        return (0.0, 0);
    }
    if hex {
        exponent *= 4;
    }
    if at(pos) | 32 == if hex { b'p' } else { b'e' } {
        let sign = usize::from(matches!(at(pos + 1), b'-' | b'+'));
        if at(pos + 1 + sign).is_ascii_digit() {
            let negative = at(pos + 1) == b'-';
            pos += 1 + sign;
            let mut value = 0;
            while at(pos).is_ascii_digit() {
                if value < 128 + 24 * 4 {
                    value = value * 10 + i32::from(at(pos) - b'0');
                }
                pos += 1;
            }
            exponent += if negative { -value } else { value };
        }
    }
    let value = if mantissa == 0 {
        0.0
    } else if hex {
        hex_float(mantissa, exponent, dropped)
    } else {
        mantissa += ((dropped | mantissa & 1) + 1) >> 2;
        decimal_float(mantissa, exponent, digits)
    };
    (signed(value), pos)
}

fn decimal_float(mantissa: u32, exponent: i32, digits: i32) -> f32 {
    if digits + exponent <= -46 {
        return 0.0;
    }
    if digits + exponent >= 40 {
        return f32::INFINITY;
    }
    // Correctly rounded, as picolibc's `__atof_engine`.
    use core::fmt::Write;
    struct Text([u8; 24], usize);
    impl Write for Text {
        fn write_str(&mut self, s: &str) -> core::fmt::Result {
            let end = self.1 + s.len();
            self.0.get_mut(self.1..end).ok_or(core::fmt::Error)?.copy_from_slice(s.as_bytes());
            self.1 = end;
            Ok(())
        }
    }
    let mut text = Text([0; 24], 0);
    let _ = write!(text, "{mantissa}e{exponent}");
    core::str::from_utf8(&text.0[..text.1]).ok().and_then(|t| t.parse().ok()).unwrap_or(0.0)
}

fn hex_float(mantissa: u32, mut exponent: i32, dropped: u32) -> f32 {
    // Two guard bits: the half, and "anything below it".
    const TOP: u64 = 1 << 25;
    let mut m = u64::from(mantissa);
    exponent += 25;
    while m < TOP {
        m <<= 1;
        exponent -= 1;
    }
    while m >= TOP << 1 || exponent < -126 {
        m = m >> 1 | m & 1;
        exponent += 1;
    }
    m |= u64::from(dropped);
    if m & 3 == 3 || m & 6 == 6 {
        m += 4;
        if m >= TOP << 1 {
            m >>= 1;
            exponent += 1;
        }
    }
    m >>= 2;
    if exponent >= 128 {
        return f32::INFINITY;
    }
    let biased = if m < 1 << 23 { 0 } else { (exponent + 127) as u32 };
    f32::from_bits(m as u32 & 0x7f_ffff | biased << 23)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn pm_strtof(text: *const c_char, end: *mut *mut c_char) -> f32 {
    // SAFETY: C strings from Lua; `end` is null or valid.
    unsafe {
        let (value, used) = parse_float(bytes(text));
        if !end.is_null() {
            *end = text.add(used).cast_mut();
        }
        value
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn pm_strcmp(a: *const c_char, b: *const c_char) -> c_int {
    // SAFETY: two C strings.
    unsafe { bytes(a).cmp(bytes(b)) as c_int }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn pm_strncmp(a: *const c_char, b: *const c_char, size: usize) -> c_int {
    // SAFETY: two C strings.
    let (a, b) = unsafe { (bytes(a), bytes(b)) };
    a[..a.len().min(size)].cmp(&b[..b.len().min(size)]) as c_int
}
#[unsafe(no_mangle)]
unsafe extern "C" fn pm_strcpy(to: *mut c_char, from: *const c_char) -> *mut c_char {
    // SAFETY: the caller's buffer holds the string and its NUL.
    unsafe {
        core::ptr::copy_nonoverlapping(from, to, bytes(from).len() + 1);
    }
    to
}
/// Finds the first byte for which `found` is true. The NUL is not tested.
unsafe fn find(text: *const c_char, found: impl Fn(u8) -> bool) -> *mut c_char {
    // SAFETY: a C string.
    match unsafe { bytes(text) }.iter().position(|b| found(*b)) {
        // SAFETY: inside the string.
        Some(at) => unsafe { text.add(at).cast_mut() },
        None => core::ptr::null_mut(),
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn pm_strchr(text: *const c_char, c: c_int) -> *mut c_char {
    // SAFETY: a C string; the end of the string is still inside it.
    unsafe { if c as u8 == 0 { text.add(bytes(text).len()).cast_mut() } else { find(text, |b| b == c as u8) } }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn pm_strpbrk(text: *const c_char, set: *const c_char) -> *mut c_char {
    // SAFETY: two C strings.
    unsafe {
        let set = bytes(set);
        find(text, |b| set.contains(&b))
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn pm_strstr(text: *const c_char, part: *const c_char) -> *mut c_char {
    // SAFETY: two C strings; a match starts inside the first one or at its end.
    unsafe {
        let (whole, part) = (bytes(text), bytes(part));
        match (0..=whole.len()).find(|start| whole[*start..].starts_with(part)) {
            Some(start) => text.add(start).cast_mut(),
            None => core::ptr::null_mut(),
        }
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn pm_strspn(text: *const c_char, set: *const c_char) -> usize {
    // SAFETY: two C strings.
    let (text, set) = unsafe { (bytes(text), bytes(set)) };
    text.iter().take_while(|b| set.contains(b)).count()
}
#[unsafe(no_mangle)]
unsafe extern "C" fn pm_memchr(data: *const c_void, c: c_int, size: usize) -> *mut c_void {
    if size == 0 {
        return core::ptr::null_mut();
    }
    // SAFETY: the caller owns `size` bytes.
    let slice = unsafe { core::slice::from_raw_parts(data.cast::<u8>(), size) };
    match slice.iter().position(|b| *b == c as u8) {
        // SAFETY: inside the slice.
        Some(at) => unsafe { data.byte_add(at).cast_mut() },
        None => core::ptr::null_mut(),
    }
}

fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t'..=b'\r')
}
macro_rules! classes {
    ($($name:ident($c:ident) = $test:expr;)*) => {
        $(#[unsafe(no_mangle)]
        extern "C" fn $name(c: c_int) -> c_int {
            u8::try_from(c).is_ok_and(|$c| $test) as c_int
        })*
    };
}
classes! {
    pm_isalnum(c) = c.is_ascii_alphanumeric();
    pm_isalpha(c) = c.is_ascii_alphabetic();
    pm_iscntrl(c) = c.is_ascii_control();
    pm_isdigit(c) = c.is_ascii_digit();
    pm_isgraph(c) = c.is_ascii_graphic();
    pm_islower(c) = c.is_ascii_lowercase();
    pm_ispunct(c) = c.is_ascii_punctuation();
    pm_isspace(c) = is_space(c);
    pm_isupper(c) = c.is_ascii_uppercase();
    pm_isxdigit(c) = c.is_ascii_hexdigit();
}
#[unsafe(no_mangle)]
extern "C" fn pm_tolower(c: c_int) -> c_int {
    u8::try_from(c).map_or(c, |b| b.to_ascii_lowercase().into())
}
#[unsafe(no_mangle)]
extern "C" fn pm_toupper(c: c_int) -> c_int {
    u8::try_from(c).map_or(c, |b| b.to_ascii_uppercase().into())
}

macro_rules! math {
    ($($name:ident = $function:path;)*) => {
        $(#[unsafe(no_mangle)]
        extern "C" fn $name(x: f32) -> f32 {
            $function(x)
        })*
    };
}
math! {
    pm_acosf = libm::acosf;
    pm_asinf = libm::asinf;
    pm_ceilf = libm::ceilf;
    pm_cosf = libm::cosf;
    pm_expf = libm::expf;
    pm_floorf = libm::floorf;
    pm_logf = libm::logf;
    pm_log2f = libm::log2f;
    pm_log10f = libm::log10f;
    pm_sinf = libm::sinf;
    pm_sqrtf = libm::sqrtf;
    pm_tanf = libm::tanf;
}
#[unsafe(no_mangle)]
extern "C" fn pm_atan2f(y: f32, x: f32) -> f32 {
    libm::atan2f(y, x)
}
#[unsafe(no_mangle)]
extern "C" fn pm_fmodf(x: f32, y: f32) -> f32 {
    libm::fmodf(x, y)
}
#[unsafe(no_mangle)]
extern "C" fn pm_powf(x: f32, y: f32) -> f32 {
    libm::powf(x, y)
}
#[unsafe(no_mangle)]
extern "C" fn pm_ldexpf(x: f32, exponent: c_int) -> f32 {
    libm::ldexpf(x, exponent)
}
#[unsafe(no_mangle)]
unsafe extern "C" fn pm_frexpf(x: f32, exponent: *mut c_int) -> f32 {
    let (fraction, e) = libm::frexpf(x);
    // SAFETY: Lua passes a local variable.
    unsafe { *exponent = e };
    fraction
}

#[unsafe(no_mangle)]
extern "C" fn pm_abort() -> ! {
    panic!("Lua error outside a protected call")
}

/// A math function by its C name, for the comparison with recorded results.
pub fn math(name: &str, x: f32, y: f32) -> Option<f32> {
    Some(match name {
        "acosf" => pm_acosf(x),
        "asinf" => pm_asinf(x),
        "atan2f" => pm_atan2f(x, y),
        "ceilf" => pm_ceilf(x),
        "cosf" => pm_cosf(x),
        "expf" => pm_expf(x),
        "floorf" => pm_floorf(x),
        "fmodf" => pm_fmodf(x, y),
        "logf" => pm_logf(x),
        "log2f" => pm_log2f(x),
        "log10f" => pm_log10f(x),
        "powf" => pm_powf(x, y),
        "sinf" => pm_sinf(x),
        "sqrtf" => pm_sqrtf(x),
        "tanf" => pm_tanf(x),
        _ => return None,
    })
}
