//! Line input for the console: a port of the linenoise version in ESP-IDF 6.1,
//! with multi-line editing, history, tab completion and hints. The byte stream
//! to the terminal is the same, which `tests/golden/console/sessions.txt` checks.
//!
//! A state machine: call [`LineEditor::start`], then [`LineEditor::key`] for each
//! byte, and send [`LineEditor::take_output`] to the terminal after every call.
use alloc::{format, string::String, vec::Vec};

const HISTORY_MAX: usize = 32;
/// With the terminating NUL of the C version.
const LINE_CAPACITY: usize = 2048;
/// Bytes that arrive faster than this, in ms, are pasted and not typed.
const PASTE_KEY_DELAY: u32 = 30;
const DEFAULT_COLUMNS: usize = 80;

const CTRL_A: u8 = 1;
const CTRL_B: u8 = 2;
const CTRL_C: u8 = 3;
const CTRL_D: u8 = 4;
const CTRL_E: u8 = 5;
const CTRL_F: u8 = 6;
const CTRL_H: u8 = 8;
const TAB: u8 = 9;
const ENTER: u8 = 10;
const CTRL_K: u8 = 11;
const CTRL_L: u8 = 12;
const CTRL_N: u8 = 14;
const CTRL_P: u8 = 16;
const CTRL_T: u8 = 20;
const CTRL_U: u8 = 21;
const CTRL_W: u8 = 23;
const ESC: u8 = 27;
const UNIT_SEPARATOR: u8 = 31;
const BACKSPACE: u8 = 127;

/// Ask the terminal with this for its status. One that knows no escape sequences
/// does not answer.
pub const PROBE: &[u8] = b"\x1b[5n";
pub const PROBE_TIMEOUT_MS: u32 = 500;
/// `read` counts the bytes of the answer so far. True when it is complete: ESC[0n
/// or ESC[3n, after anything else.
pub fn probe_answered(read: &mut u32, byte: u8) -> bool {
    *read += (*read > 0 || byte == ESC) as u32;
    *read == 4
}

/// What the editor needs to know about commands.
pub trait Names {
    /// All commands that start with the typed text.
    fn complete(&self, prefix: &str) -> Vec<&'static str>;
    /// Arguments to show behind a complete command name.
    fn hint(&self, name: &str) -> Option<&'static str>;
}

#[derive(PartialEq, Eq, Debug)]
pub enum Event {
    /// The line needs more input.
    Editing,
    /// The line is ready. Only its printable ASCII is kept.
    Line(String),
    /// The user gave up the line.
    Cancelled,
}

enum State {
    /// No escape sequences: only echo and backspace.
    Dumb,
    /// Waiting for the cursor column, to find the width of the terminal. `start`
    /// is the column before the cursor went to the right margin.
    Column {
        answer: Vec<u8>,
        start: Option<i32>,
    },
    Editing,
    /// After ESC, with the bytes since then.
    Escape([u8; 2], usize),
    /// Cycling through completions. One more state is the original text.
    Completing {
        choices: Vec<&'static str>,
        index: usize,
    },
}

pub struct LineEditor {
    prompt: &'static str,
    dumb: bool,
    history: Vec<Vec<u8>>,
    state: State,
    line: Line,
    out: Vec<u8>,
}

/// The line being edited.
#[derive(Default)]
struct Line {
    text: Vec<u8>,
    cursor: usize,
    /// Cursor position at the last refresh.
    old_cursor: usize,
    columns: usize,
    /// Most rows used so far.
    max_rows: usize,
    /// Distance from the newest history entry.
    history_index: usize,
}

/// The part of a buffer that C string functions see.
fn c_str(text: &[u8]) -> &[u8] {
    text.split(|b| *b == 0).next().unwrap_or(&[])
}
/// For [`Names`]; what is no UTF-8 matches no command.
fn typed(text: &[u8]) -> &str {
    core::str::from_utf8(c_str(text)).unwrap_or("\0")
}

impl LineEditor {
    /// `dumb`: the terminal does not know escape sequences.
    pub fn new(prompt: &'static str, dumb: bool) -> Self {
        let state = State::Dumb;
        LineEditor { prompt, dumb, history: Vec::new(), state, line: Line::default(), out: Vec::new() }
    }

    /// Text for the terminal since the last call.
    pub fn take_output(&mut self) -> Vec<u8> {
        core::mem::take(&mut self.out)
    }

    /// Begins a new line.
    pub fn start(&mut self) {
        self.line = Line::default();
        if self.dumb {
            self.state = State::Dumb;
            self.print(self.prompt.as_bytes());
        } else {
            self.ask_column(None);
        }
    }

    /// Adds a line unless it repeats the last one.
    pub fn add_history(&mut self, line: &[u8]) {
        if self.history.last().is_some_and(|last| last == line) {
            return;
        }
        if self.history.len() == HISTORY_MAX {
            self.history.remove(0);
        }
        self.history.push(line.into());
    }

    /// Handles one byte that came after `waited_ms` of silence.
    pub fn key(&mut self, byte: u8, waited_ms: u32, names: &dyn Names) -> Event {
        match core::mem::replace(&mut self.state, State::Editing) {
            State::Dumb => {
                self.state = State::Dumb;
                self.dumb_key(byte)
            }
            State::Column { answer, start } => {
                self.column_key(answer, start, byte);
                Event::Editing
            }
            State::Editing if waited_ms < PASTE_KEY_DELAY && byte != ENTER => {
                // Pasting: only at the end of the line, and without a refresh.
                if self.line.has_room() && self.line.cursor == self.line.text.len() {
                    self.line.text.push(byte);
                    self.line.cursor += 1;
                    self.print(&[byte]);
                }
                Event::Editing
            }
            State::Editing if byte == TAB => {
                let choices = names.complete(typed(&self.line.text));
                if choices.is_empty() {
                    self.print(b"\x07");
                } else {
                    self.refresh(choices.first().copied(), Some(names));
                    self.state = State::Completing { choices, index: 0 };
                }
                Event::Editing
            }
            State::Editing => self.edit_key(byte, names),
            State::Escape(sequence, count) => {
                self.escape_key(sequence, count, byte, names);
                Event::Editing
            }
            State::Completing { choices, index } => self.complete_key(choices, index, byte, names),
        }
    }

    fn print(&mut self, text: &[u8]) {
        self.out.extend_from_slice(text);
    }
    fn finish(&mut self) -> Event {
        self.print(b"\n");
        let text = c_str(&self.line.text).iter().filter(|b| (0x20..0x7f).contains(*b));
        Event::Line(text.map(|b| *b as char).collect())
    }
    fn cancel(&mut self) -> Event {
        self.print(b"\n");
        Event::Cancelled
    }

    fn dumb_key(&mut self, byte: u8) -> Event {
        match byte {
            b'\n' => return self.finish(),
            BACKSPACE | CTRL_H => {
                // An empty line ignores backspace, to keep the prompt.
                if self.line.text.pop().is_none() {
                    return Event::Editing;
                }
                // Windows CMD: erase the symbol under the cursor.
                self.print(b"\x08 ");
            }
            0..=UNIT_SEPARATOR => return Event::Editing,
            _ => self.line.text.push(byte),
        }
        self.print(&[byte]);
        // A full buffer ends the line.
        if self.line.text.len() + 1 == LINE_CAPACITY { self.finish() } else { Event::Editing }
    }

    /// Asks the terminal for the cursor column.
    fn ask_column(&mut self, start: Option<i32>) {
        // The C code also sends the terminating NUL.
        self.print(b"\x1b[6n\0");
        self.state = State::Column { answer: Vec::new(), start };
    }
    /// The answer is ESC [ row ; column R. Some UARTs add newlines.
    fn column_key(&mut self, mut answer: Vec<u8>, start: Option<i32>, byte: u8) {
        if byte != b'R' {
            if byte != b'\n' {
                answer.push(byte);
            }
            if answer.len() < 31 {
                self.state = State::Column { answer, start };
                return;
            }
        }
        match (start, parse_column(&answer)) {
            (None, Some(start)) => {
                // Go to the right margin and ask again.
                self.print(b"\x1b[999C\0");
                self.ask_column(Some(start));
            }
            (Some(start), Some(columns)) if columns > 0 => {
                if columns > start {
                    self.print(format!("\x1b[{}D", columns - start).as_bytes());
                }
                self.begin_editing(columns as usize);
            }
            _ => self.begin_editing(DEFAULT_COLUMNS),
        }
    }

    fn begin_editing(&mut self, columns: usize) {
        self.line.columns = columns.max(DEFAULT_COLUMNS);
        // The newest history entry is always the current line.
        self.add_history(b"");
        self.print(self.prompt.as_bytes());
        self.state = State::Editing;
    }

    fn edit_key(&mut self, key: u8, names: &dyn Names) -> Event {
        let end = self.line.text.len();
        match key {
            ENTER => {
                self.history.pop();
                self.move_to(end, names);
                // Leave the line as the user typed it, without the hint.
                self.refresh(None, None);
                return self.finish();
            }
            CTRL_C => return self.cancel(),
            BACKSPACE | CTRL_H => {
                if self.line.cursor > 0 {
                    self.line.cursor -= 1;
                    self.line.text.remove(self.line.cursor);
                    self.show(names);
                }
            }
            CTRL_D => {
                if self.line.text.is_empty() {
                    self.history.pop();
                    return self.cancel();
                }
                self.delete(names);
            }
            CTRL_T => {
                let line = &mut self.line;
                if line.cursor > 0 && line.cursor < end {
                    line.text.swap(line.cursor - 1, line.cursor);
                    if line.cursor != end - 1 {
                        line.cursor += 1;
                    }
                    self.show(names);
                }
            }
            CTRL_B => self.left(names),
            CTRL_F => self.right(names),
            CTRL_P => self.recall(true, names),
            CTRL_N => self.recall(false, names),
            CTRL_U => {
                self.line.text.clear();
                self.line.cursor = 0;
                self.show(names);
            }
            CTRL_K => {
                self.line.text.truncate(self.line.cursor);
                self.show(names);
            }
            CTRL_A => self.move_to(0, names),
            CTRL_E => self.move_to(end, names),
            CTRL_L => {
                self.print(b"\x1b[H\x1b[2J");
                self.show(names);
            }
            CTRL_W => self.delete_word(names),
            ESC => self.state = State::Escape([0; 2], 0),
            _ if self.line.has_room() => {
                self.line.text.insert(self.line.cursor, key);
                self.line.cursor += 1;
                self.show(names);
            }
            _ => {}
        }
        Event::Editing
    }

    fn escape_key(&mut self, mut sequence: [u8; 2], count: usize, byte: u8, names: &dyn Names) {
        let more = match count {
            0 => byte == b'[' || byte == b'O',
            1 => sequence[0] == b'[' && byte.is_ascii_digit(),
            _ => false,
        };
        if more {
            sequence[count] = byte;
            self.state = State::Escape(sequence, count + 1);
            return;
        }
        match (&sequence[..count], byte) {
            (b"[3", b'~') => self.delete(names),
            (b"[", b'A') => self.recall(true, names),
            (b"[", b'B') => self.recall(false, names),
            (b"[", b'C') => self.right(names),
            (b"[", b'D') => self.left(names),
            (b"[" | b"O", b'H') => self.move_to(0, names),
            (b"[" | b"O", b'F') => self.move_to(self.line.text.len(), names),
            _ => {}
        }
    }

    fn complete_key(&mut self, choices: Vec<&'static str>, mut index: usize, byte: u8, names: &dyn Names) -> Event {
        let choice = choices.get(index).copied();
        match byte {
            TAB => {
                index = (index + 1) % (choices.len() + 1);
                if index == choices.len() {
                    self.print(b"\x07");
                }
                self.refresh(choices.get(index).copied(), Some(names));
                self.state = State::Completing { choices, index };
                return Event::Editing;
            }
            ESC => {
                if choice.is_some() {
                    self.show(names);
                }
            }
            _ => {
                if let Some(choice) = choice {
                    self.line.text = choice.into();
                    self.line.cursor = self.line.text.len();
                }
            }
        }
        // The C code skips a NUL here.
        if byte == 0 { Event::Editing } else { self.edit_key(byte, names) }
    }

    /// Replaces the line with the previous or next history entry.
    fn recall(&mut self, previous: bool, names: &dyn Names) {
        if self.history.len() <= 1 {
            return;
        }
        let line = &mut self.line;
        // Keep edits to the entry we leave.
        let last = self.history.len() - 1;
        self.history[last - line.history_index] = c_str(&line.text).into();
        line.history_index = match (previous, line.history_index) {
            (true, index) if index < last => index + 1,
            (false, index) if index > 0 => index - 1,
            _ => return,
        };
        line.text = self.history[last - line.history_index].clone();
        line.text.truncate(LINE_CAPACITY - 2);
        line.cursor = line.text.len();
        self.show(names);
    }

    fn delete(&mut self, names: &dyn Names) {
        if self.line.cursor < self.line.text.len() {
            self.line.text.remove(self.line.cursor);
            self.show(names);
        }
    }
    fn delete_word(&mut self, names: &dyn Names) {
        let line = &mut self.line;
        let end = line.cursor;
        while line.cursor > 0 && line.text[line.cursor - 1] == b' ' {
            line.cursor -= 1;
        }
        while line.cursor > 0 && line.text[line.cursor - 1] != b' ' {
            line.cursor -= 1;
        }
        line.text.drain(line.cursor..end);
        self.show(names);
    }
    fn move_to(&mut self, cursor: usize, names: &dyn Names) {
        if self.line.cursor != cursor {
            self.line.cursor = cursor;
            self.show(names);
        }
    }
    fn left(&mut self, names: &dyn Names) {
        self.move_to(self.line.cursor.saturating_sub(1), names);
    }
    fn right(&mut self, names: &dyn Names) {
        self.move_to((self.line.cursor + 1).min(self.line.text.len()), names);
    }

    fn show(&mut self, names: &dyn Names) {
        self.refresh(None, Some(names));
    }

    /// Redraws the prompt and the line, or `instead` with the cursor at its end.
    /// Shows a hint if there are `names`.
    fn refresh(&mut self, instead: Option<&str>, names: Option<&dyn Names>) {
        let line = &mut self.line;
        let out = &mut self.out;
        let text = instead.map_or(&line.text[..], str::as_bytes);
        let cursor = instead.map_or(line.cursor, str::len);
        let columns = line.columns;
        let prompt_width = visible_width(self.prompt);
        let used = prompt_width + text.len();
        let mut rows = used.div_ceil(columns);
        let row = (prompt_width + line.old_cursor + columns) / columns;
        let old_rows = line.max_rows;
        line.max_rows = line.max_rows.max(rows);

        // Go to the last old row, then clear every row on the way up.
        if old_rows > row {
            out.extend_from_slice(format!("\x1b[{}B", old_rows - row).as_bytes());
        }
        for _ in 1..old_rows {
            out.extend_from_slice(b"\r\x1b[0K\x1b[1A");
        }
        out.extend_from_slice(b"\r\x1b[0K");
        out.extend_from_slice(self.prompt.as_bytes());
        out.extend_from_slice(text);
        if used < columns
            && let Some(hint) = names.and_then(|names| names.hint(typed(text)))
        {
            // The console puts a space between name and hint. Cyan, as the C firmware sets it.
            let hint = format!(" {hint}");
            out.extend_from_slice(b"\x1b[0;36;49m");
            out.extend_from_slice(&hint.as_bytes()[..hint.len().min(columns - used)]);
            out.extend_from_slice(b"\x1b[0m");
        }
        // At the very end of a row the cursor needs the next one.
        if cursor > 0 && cursor == text.len() && (cursor + prompt_width).is_multiple_of(columns) {
            out.extend_from_slice(b"\n\r");
            rows += 1;
            line.max_rows = line.max_rows.max(rows);
        }
        let new_row = (prompt_width + cursor + columns) / columns;
        if rows > new_row {
            out.extend_from_slice(format!("\x1b[{}A", rows - new_row).as_bytes());
        }
        match (prompt_width + cursor) % columns {
            0 => out.push(b'\r'),
            column => out.extend_from_slice(format!("\r\x1b[{column}C").as_bytes()),
        }
        line.old_cursor = cursor;
    }
}

impl Line {
    fn has_room(&self) -> bool {
        self.text.len() < LINE_CAPACITY - 1
    }
}

/// Width of the prompt without its colour sequences.
fn visible_width(prompt: &str) -> usize {
    let mut width = 0;
    let mut escape = false;
    for byte in prompt.bytes() {
        match byte {
            ESC => escape = true,
            b'm' if escape => escape = false,
            _ => width += !escape as usize,
        }
    }
    width
}

/// The column in ESC [ row ; column.
fn parse_column(answer: &[u8]) -> Option<i32> {
    let (_, rest) = scan_int(c_str(answer.strip_prefix(b"\x1b[")?))?;
    Some(scan_int(rest.strip_prefix(b";")?)?.0)
}

/// `sscanf("%d")`.
fn scan_int(text: &[u8]) -> Option<(i32, &[u8])> {
    let text = text.trim_ascii_start();
    let digits_at = matches!(text.first(), Some(b'+' | b'-')) as usize;
    let end = text[digits_at..].iter().position(|b| !b.is_ascii_digit()).map_or(text.len(), |n| digits_at + n);
    let value = core::str::from_utf8(&text[..end]).ok()?.parse().ok()?;
    Some((value, &text[end..]))
}
