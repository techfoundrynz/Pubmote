//! A multi-tap text editor with 12 keys, independent of Slint and of its caller.
use alloc::string::{String, ToString};

const LETTERS: [&str; 12] = ["abc", "def", "ghi", "jkl", "mno", "pqr", "stu", "vwx", "yz", "", " ", ""];
const DIGITS: [&str; 12] = ["1", "2", "3", "4", "5", "6", "7", "8", "9", ".", "0", ""];
const SYMBOLS: [&str; 12] = [".,?", "!@#", "$%&", "*+=", "-_/", "\\|~", "()[]", "{}<>", "'\"`", ":;^", " ", ""];
/// Presses of one key within this time choose its next character.
const CYCLE_MS: u64 = 1000;
const KEY_CASE: usize = 9;
const KEY_SPACE: usize = 10;
const KEY_DELETE: usize = 11;

pub struct Keypad {
    text: String,
    /// 0 letters, 1 digits, 2 symbols.
    mode: usize,
    uppercase: bool,
    /// In bytes.
    limit: usize,
    /// The key that can still change the last character.
    pending: Option<usize>,
    step: usize,
    last_ms: u64,
}
impl Default for Keypad {
    fn default() -> Self {
        Self::new()
    }
}
impl Keypad {
    pub const fn new() -> Self {
        Keypad { text: String::new(), mode: 0, uppercase: false, limit: 32, pending: None, step: 0, last_ms: 0 }
    }
    pub fn value(&self) -> &str {
        &self.text
    }
    pub fn current_mode(&self) -> usize {
        self.mode
    }
    pub fn is_uppercase(&self) -> bool {
        self.uppercase
    }
    /// Starts with `initial`, cut to `max_bytes` without splitting a character.
    pub fn reset(&mut self, initial: &str, max_bytes: usize) {
        let end = initial.floor_char_boundary(max_bytes);
        *self = Keypad { text: initial[..end].to_string(), limit: max_bytes, ..Keypad::new() };
    }
    /// Keeps the last character: the next press starts a new one.
    pub fn commit(&mut self) {
        self.pending = None;
    }
    fn group(&self, key: usize) -> &'static str {
        [&LETTERS, &DIGITS, &SYMBOLS][self.mode][key]
    }
    fn cased(&self, c: char) -> char {
        if self.uppercase && self.mode == 0 { c.to_ascii_uppercase() } else { c }
    }
    pub fn label(&self, key: i32) -> String {
        let Some(key) = usize::try_from(key).ok().filter(|k| *k <= KEY_DELETE) else { return String::new() };
        match key {
            KEY_DELETE => "Del".into(),
            KEY_CASE if self.mode == 0 => if self.uppercase { "ABC" } else { "abc" }.into(),
            KEY_SPACE if self.mode != 1 => "Space".into(),
            _ => self.group(key).chars().map(|c| self.cased(c)).collect(),
        }
    }
    pub fn next_mode(&mut self) {
        self.commit();
        self.mode = (self.mode + 1) % 3;
    }
    pub fn press(&mut self, key: i32, now_ms: u64) {
        let Some(key) = usize::try_from(key).ok().filter(|k| *k <= KEY_DELETE) else { return };
        if key == KEY_DELETE {
            self.commit();
            self.text.pop();
            return;
        }
        if key == KEY_CASE && self.mode == 0 {
            self.commit();
            self.uppercase = !self.uppercase;
            return;
        }
        let group = self.group(key).as_bytes();
        let cycling = self.pending == Some(key) && now_ms >= self.last_ms && now_ms - self.last_ms < CYCLE_MS;
        if cycling {
            self.step = (self.step + 1) % group.len();
            self.text.pop();
        } else {
            self.commit();
            self.step = 0;
            if self.text.len() >= self.limit {
                return;
            }
        }
        self.text.push(self.cased(group[self.step] as char));
        self.pending = (self.mode != 1 && group.len() > 1).then_some(key);
        self.last_ms = now_ms;
    }
}
