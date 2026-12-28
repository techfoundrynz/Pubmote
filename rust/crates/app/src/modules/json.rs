//! JSON with the exact output of cJSON's `PrintUnformatted` and the same
//! accepted input as cJSON 1.7.19, which the web flasher and the settings
//! protocol depend on.
//!
//! [`JsonWriter`] writes straight into any `fmt::Write`, so a large reply needs
//! no tree in memory. [`Json`] is the tree, mainly for parsed input.
use alloc::{string::String, vec::Vec};
use core::fmt::{self, Write};

/// `CJSON_NESTING_LIMIT` of the sdkconfig files.
const NESTING_LIMIT: usize = 1000;

#[derive(Clone, PartialEq, Debug)]
pub enum Json {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    pub fn object() -> Json {
        Json::Object(Vec::new())
    }

    /// Appends a member to an object, like `cJSON_AddItemToObject`: an existing
    /// member with the same name stays. No effect on other values.
    pub fn add(&mut self, key: &str, value: impl Into<Json>) -> &mut Json {
        if let Json::Object(members) = self {
            members.push((key.into(), value.into()));
        }
        self
    }

    /// First member with this exact name.
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Object(members) => members.iter().find(|(name, _)| name == key).map(|(_, value)| value),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::String(text) => Some(text),
            _ => None,
        }
    }

    pub fn as_number(&self) -> Option<f64> {
        match self {
            Json::Number(number) => Some(*number),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[Json]> {
        match self {
            Json::Array(items) => Some(items),
            _ => None,
        }
    }

    pub fn to_text(&self) -> String {
        let mut text = String::new();
        let _ = JsonWriter::new(&mut text).value(self);
        text
    }

    /// `cJSON_ParseWithOpts(.., require_null_terminated = true)`. Like a C
    /// string, the text ends at its first NUL.
    pub fn parse(text: &str) -> Option<Json> {
        let mut parser = Parser { text: until_nul(text).as_bytes(), at: 0, depth: 0 };
        // cJSON wants at least 5 bytes, counting the terminator.
        if parser.text.len() >= 4 && parser.text.starts_with(b"\xEF\xBB\xBF") {
            parser.at = 3;
        }
        parser.skip_whitespace();
        let value = parser.value()?;
        parser.skip_whitespace();
        (parser.at == parser.text.len()).then_some(value)
    }
}

impl From<bool> for Json {
    fn from(v: bool) -> Json {
        Json::Bool(v)
    }
}
impl From<f64> for Json {
    fn from(v: f64) -> Json {
        Json::Number(v)
    }
}
impl From<i32> for Json {
    fn from(v: i32) -> Json {
        Json::Number(v as f64)
    }
}
impl From<u32> for Json {
    fn from(v: u32) -> Json {
        Json::Number(v as f64)
    }
}
impl From<&str> for Json {
    fn from(v: &str) -> Json {
        Json::String(v.into())
    }
}
impl From<Vec<Json>> for Json {
    fn from(v: Vec<Json>) -> Json {
        Json::Array(v)
    }
}

fn until_nul(text: &str) -> &str {
    text.split('\0').next().unwrap_or("")
}

/// JSON that is written while it is printed, without a copy in memory. `write`
/// may run more than once and must not log.
pub fn json_text(write: impl Fn(&mut JsonWriter) -> fmt::Result) -> impl fmt::Display {
    fmt::from_fn(move |f| write(&mut JsonWriter::new(f)))
}

/// Writes JSON in document order. The caller opens and closes the containers.
pub struct JsonWriter<'a> {
    out: &'a mut dyn Write,
    comma: bool,
}

impl<'a> JsonWriter<'a> {
    pub fn new(out: &'a mut dyn Write) -> Self {
        JsonWriter { out, comma: false }
    }

    fn separate(&mut self) -> fmt::Result {
        if core::mem::replace(&mut self.comma, true) { self.out.write_char(',') } else { Ok(()) }
    }
    pub fn open(&mut self, bracket: char) -> fmt::Result {
        self.separate()?;
        self.comma = false;
        self.out.write_char(bracket)
    }
    pub fn close(&mut self, bracket: char) -> fmt::Result {
        self.comma = true;
        self.out.write_char(bracket)
    }
    pub fn key(&mut self, key: &str) -> fmt::Result {
        self.separate()?;
        write_string(self.out, key)?;
        self.comma = false;
        self.out.write_char(':')
    }
    pub fn string(&mut self, value: &str) -> fmt::Result {
        self.separate()?;
        write_string(self.out, value)
    }
    pub fn number(&mut self, value: f64) -> fmt::Result {
        self.separate()?;
        write_number(self.out, value)
    }
    pub fn bool(&mut self, value: bool) -> fmt::Result {
        self.separate()?;
        self.out.write_str(if value { "true" } else { "false" })
    }

    pub fn member_string(&mut self, key: &str, value: &str) -> fmt::Result {
        self.key(key)?;
        self.string(value)
    }
    pub fn member_number(&mut self, key: &str, value: f64) -> fmt::Result {
        self.key(key)?;
        self.number(value)
    }
    pub fn member_bool(&mut self, key: &str, value: bool) -> fmt::Result {
        self.key(key)?;
        self.bool(value)
    }
    pub fn member_open(&mut self, key: &str, bracket: char) -> fmt::Result {
        self.key(key)?;
        self.open(bracket)
    }

    pub fn value(&mut self, value: &Json) -> fmt::Result {
        match value {
            Json::Null => {
                self.separate()?;
                self.out.write_str("null")
            }
            Json::Bool(v) => self.bool(*v),
            Json::Number(v) => self.number(*v),
            Json::String(v) => self.string(v),
            Json::Array(items) => {
                self.open('[')?;
                for item in items {
                    self.value(item)?;
                }
                self.close(']')
            }
            Json::Object(members) => {
                self.open('{')?;
                for (key, item) in members {
                    self.key(key)?;
                    self.value(item)?;
                }
                self.close('}')
            }
        }
    }
}

fn write_string(out: &mut dyn Write, text: &str) -> fmt::Result {
    let text = until_nul(text);
    out.write_char('"')?;
    let mut plain = 0;
    for (i, byte) in text.bytes().enumerate() {
        if byte >= 32 && byte != b'"' && byte != b'\\' {
            continue;
        }
        out.write_str(&text[plain..i])?;
        plain = i + 1;
        match byte {
            b'"' => out.write_str("\\\""),
            b'\\' => out.write_str("\\\\"),
            0x08 => out.write_str("\\b"),
            0x0C => out.write_str("\\f"),
            b'\n' => out.write_str("\\n"),
            b'\r' => out.write_str("\\r"),
            b'\t' => out.write_str("\\t"),
            _ => write!(out, "\\u{byte:04x}"),
        }?;
    }
    out.write_str(&text[plain..])?;
    out.write_char('"')
}

/// A short fixed buffer, so numbers need no heap.
struct Digits {
    text: [u8; 32],
    len: usize,
}
impl Digits {
    fn as_str(&self) -> &str {
        core::str::from_utf8(&self.text[..self.len]).unwrap_or("")
    }
}
impl Write for Digits {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let end = self.len + s.len();
        self.text.get_mut(self.len..end).ok_or(fmt::Error)?.copy_from_slice(s.as_bytes());
        self.len = end;
        Ok(())
    }
}

fn write_number(out: &mut dyn Write, number: f64) -> fmt::Result {
    if !number.is_finite() {
        return out.write_str("null");
    }
    // cJSON keeps a saturated int beside the double.
    if number == (number as i32) as f64 {
        return write!(out, "{}", number as i32);
    }
    let mut text = Digits { text: [0; 32], len: 0 };
    write_general(&mut text, number, 15)?;
    let back: f64 = text.as_str().parse().unwrap_or(f64::NAN);
    let close = libm::fabs(back - number) <= libm::fmax(libm::fabs(back), libm::fabs(number)) * f64::EPSILON;
    if !close {
        text.len = 0;
        write_general(&mut text, number, 17)?;
    }
    out.write_str(text.as_str())
}

/// C's `%.<precision>g`.
fn write_general(out: &mut Digits, number: f64, precision: usize) -> fmt::Result {
    let mut scientific = Digits { text: [0; 32], len: 0 };
    write!(scientific, "{:.*e}", precision - 1, libm::fabs(number))?;
    let (mantissa, exponent) = scientific.as_str().split_once('e').ok_or(fmt::Error)?;
    let exponent: i32 = exponent.parse().map_err(|_| fmt::Error)?;
    let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
    if number < 0.0 {
        out.write_char('-')?;
    }
    if exponent < -4 || exponent >= precision as i32 {
        let sign = if exponent < 0 { '-' } else { '+' };
        return write!(out, "{mantissa}e{sign}{:02}", exponent.unsigned_abs());
    }
    let mut digits = mantissa.bytes().filter(|b| *b != b'.').map(char::from);
    if exponent < 0 {
        out.write_str("0.")?;
        for _ in 1..-exponent {
            out.write_char('0')?;
        }
    } else {
        for _ in 0..=exponent {
            out.write_char(digits.next().unwrap_or('0'))?;
        }
        if digits.clone().next().is_some() {
            out.write_char('.')?;
        }
    }
    digits.try_for_each(|digit| out.write_char(digit))
}

struct Parser<'a> {
    text: &'a [u8],
    at: usize,
    depth: usize,
}

impl Parser<'_> {
    fn peek(&self) -> u8 {
        // cJSON sees the terminator of the C string.
        self.text.get(self.at).copied().unwrap_or(0)
    }
    /// cJSON skips every control character, not only JSON whitespace.
    fn skip_whitespace(&mut self) {
        while self.text.get(self.at).is_some_and(|b| *b <= 32) {
            self.at += 1;
        }
    }
    fn literal(&mut self, word: &str) -> bool {
        let found = self.text[self.at..].starts_with(word.as_bytes());
        if found {
            self.at += word.len();
        }
        found
    }

    /// Recursive like cJSON. Callers with little stack must bound the nesting.
    fn value(&mut self) -> Option<Json> {
        if self.literal("null") {
            return Some(Json::Null);
        }
        if self.literal("false") {
            return Some(Json::Bool(false));
        }
        if self.literal("true") {
            return Some(Json::Bool(true));
        }
        match self.peek() {
            b'"' => self.string().map(Json::String),
            b'-' | b'0'..=b'9' => self.number(),
            b'[' => {
                let mut items = Vec::new();
                self.list(b']', |parser| {
                    items.push(parser.value()?);
                    Some(())
                })?;
                Some(Json::Array(items))
            }
            b'{' => {
                let mut members = Vec::new();
                self.list(b'}', |parser| {
                    let key = parser.string()?;
                    parser.skip_whitespace();
                    if parser.peek() != b':' {
                        return None;
                    }
                    parser.at += 1;
                    parser.skip_whitespace();
                    members.push((key, parser.value()?));
                    Some(())
                })?;
                Some(Json::Object(members))
            }
            _ => None,
        }
    }

    fn list(&mut self, end: u8, mut item: impl FnMut(&mut Self) -> Option<()>) -> Option<()> {
        if self.depth >= NESTING_LIMIT {
            return None;
        }
        self.depth += 1;
        self.at += 1;
        self.skip_whitespace();
        if self.peek() != end {
            loop {
                item(self)?;
                self.skip_whitespace();
                if self.peek() != b',' {
                    break;
                }
                self.at += 1;
                self.skip_whitespace();
            }
            if self.peek() != end {
                return None;
            }
        }
        self.depth -= 1;
        self.at += 1;
        Some(())
    }

    /// The longest prefix `strtod` accepts, so `01`, `1.` and `-.5` are numbers.
    fn number(&mut self) -> Option<Json> {
        let start = self.at;
        let digits = |parser: &mut Self| {
            let from = parser.at;
            while parser.peek().is_ascii_digit() {
                parser.at += 1;
            }
            parser.at > from
        };
        if self.peek() == b'-' {
            self.at += 1;
        }
        let whole = digits(self);
        let point = self.at;
        if self.peek() == b'.' {
            self.at += 1;
            if !digits(self) && !whole {
                self.at = point;
            }
        }
        if self.at == point && !whole {
            return None;
        }
        let mantissa_end = self.at;
        if matches!(self.peek(), b'e' | b'E') {
            self.at += 1;
            if matches!(self.peek(), b'+' | b'-') {
                self.at += 1;
            }
            if !digits(self) {
                self.at = mantissa_end;
            }
        }
        core::str::from_utf8(&self.text[start..self.at]).ok()?.parse().ok().map(Json::Number)
    }

    fn string(&mut self) -> Option<String> {
        if self.peek() != b'"' {
            return None;
        }
        self.at += 1;
        let start = self.at;
        loop {
            match self.text.get(self.at)? {
                b'"' => break,
                b'\\' => self.at += 2,
                _ => self.at += 1,
            }
        }
        let end = self.at;
        self.at += 1;
        let mut raw = &self.text[start..end];
        let mut out = Vec::with_capacity(raw.len());
        while let [first, rest @ ..] = raw {
            if *first != b'\\' {
                out.push(*first);
                raw = rest;
                continue;
            }
            let used = match rest.first()? {
                b'b' => push(&mut out, 0x08),
                b'f' => push(&mut out, 0x0C),
                b'n' => push(&mut out, b'\n'),
                b'r' => push(&mut out, b'\r'),
                b't' => push(&mut out, b'\t'),
                c @ (b'"' | b'\\' | b'/') => push(&mut out, *c),
                b'u' => utf16_escape(raw, &mut out)?,
                _ => return None,
            };
            raw = &raw[used..];
        }
        // cJSON strings are C strings: a NUL, also from an invalid \u escape, ends them.
        if let Some(nul) = out.iter().position(|b| *b == 0) {
            out.truncate(nul);
        }
        String::from_utf8(out).ok()
    }
}

fn push(out: &mut Vec<u8>, byte: u8) -> usize {
    out.push(byte);
    2
}

/// Four hex digits; cJSON reads anything else as 0.
fn hex4(digits: &[u8]) -> u32 {
    digits[..4].iter().try_fold(0, |sum, d| Some(sum << 4 | (*d as char).to_digit(16)?)).unwrap_or(0)
}

/// `raw` starts with `\u`. Returns how many bytes the escape used.
fn utf16_escape(raw: &[u8], out: &mut Vec<u8>) -> Option<usize> {
    let first = hex4(raw.get(2..6)?);
    let (code, used) = match first {
        0xDC00..=0xDFFF => return None,
        0xD800..=0xDBFF => {
            let second = raw.get(6..12)?;
            if !second.starts_with(b"\\u") {
                return None;
            }
            let low = hex4(&second[2..]);
            if !(0xDC00..=0xDFFF).contains(&low) {
                return None;
            }
            (0x10000 + ((first & 0x3FF) << 10 | (low & 0x3FF)), 12)
        }
        _ => (first, 6),
    };
    out.extend_from_slice(char::from_u32(code)?.encode_utf8(&mut [0; 4]).as_bytes());
    Some(used)
}
