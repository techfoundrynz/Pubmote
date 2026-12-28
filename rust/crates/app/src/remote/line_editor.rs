//! Line input for the console: a port of the linenoise version in ESP-IDF 6.1,
//! with multi-line editing, history, tab completion and hints. The byte stream
//! to the terminal is the same, which `tests/golden/console/sessions.txt` checks.
use alloc::{format, string::String, vec::Vec};
use core::fmt::Write;
use pm_hal::{console, time};

const HISTORY_MAX: usize = 32;
/// With the terminating NUL of the C version.
const LINE_CAPACITY: usize = 2048;
/// Bytes that arrive faster than this, in ms, are pasted and not typed.
const PASTE_KEY_DELAY: i64 = 30;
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

/// Asks the terminal for its status. A terminal that does not answer cannot
/// handle escape sequences. Takes up to 500 ms.
///
/// Known flaw of the original: only 4 reads are counted, and without the console
/// driver there is no input at all, so USB terminals always count as dumb.
pub fn probe() -> bool {
    console::write(b"\x1b[5n");
    console::flush();
    let mut received = 0;
    for _ in 0..50 {
        pm_hal::task::delay_ms(10);
        // The answer is ESC[0n or ESC[3n; skip anything before it.
        match console::try_read() {
            Some(ESC) => received += 1,
            Some(_) if received > 0 => received += 1,
            _ => {}
        }
        if received == 4 {
            return true;
        }
    }
    false
}

pub struct LineEditor {
    prompt: &'static str,
    /// The terminal does not know escape sequences.
    dumb: bool,
    history: Vec<Vec<u8>>,
    /// All commands that start with the typed text.
    complete: fn(&str) -> Vec<&'static str>,
    /// Arguments to show behind a complete command name.
    hint: fn(&str) -> Option<&'static str>,
}

/// The line being edited.
struct Line {
    text: Vec<u8>,
    cursor: usize,
    /// Cursor position at the last refresh.
    old_cursor: usize,
    prompt_width: usize,
    columns: usize,
    /// Most rows used so far.
    max_rows: usize,
    /// Distance from the newest history entry.
    history_index: usize,
}

fn read() -> Option<u8> {
    console::read()
}
/// The part of a buffer that C string functions see.
fn c_str(text: &[u8]) -> &[u8] {
    text.split(|b| *b == 0).next().unwrap_or(&[])
}
/// For callbacks; what is no UTF-8 matches no command.
fn typed(text: &[u8]) -> &str {
    core::str::from_utf8(c_str(text)).unwrap_or("\0")
}

impl LineEditor {
    pub fn new(
        prompt: &'static str, dumb: bool, complete: fn(&str) -> Vec<&'static str>,
        hint: fn(&str) -> Option<&'static str>,
    ) -> Self {
        LineEditor { prompt, dumb, history: Vec::new(), complete, hint }
    }

    /// Reads one line. `None` when input ended or the user cancelled the line.
    /// Only printable ASCII is kept.
    pub fn read_line(&mut self) -> Option<String> {
        let line = if self.dumb { self.read_dumb() } else { self.edit() };
        console::write(b"\n");
        let line = line?;
        Some(c_str(&line).iter().filter(|b| (0x20..0x7f).contains(*b)).map(|b| *b as char).collect())
    }

    fn read_dumb(&self) -> Option<Vec<u8>> {
        console::write(self.prompt.as_bytes());
        let mut line = Vec::new();
        while line.len() + 1 < LINE_CAPACITY {
            let byte = read()?;
            match byte {
                b'\n' => break,
                BACKSPACE | CTRL_H => {
                    // An empty line ignores backspace, to keep the prompt.
                    if line.pop().is_none() {
                        continue;
                    }
                    // Windows CMD: erase the symbol under the cursor.
                    console::write(b"\x08 ");
                }
                0..=UNIT_SEPARATOR => continue,
                _ => line.push(byte),
            }
            console::write(&[byte]);
        }
        Some(line)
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

    fn edit(&mut self) -> Option<Vec<u8>> {
        let mut line = Line {
            columns: columns().max(DEFAULT_COLUMNS),
            text: Vec::new(),
            cursor: 0,
            old_cursor: 0,
            prompt_width: 0,
            max_rows: 0,
            history_index: 0,
        };
        // The newest history entry is always the current line.
        self.add_history(b"");
        console::write(self.prompt.as_bytes());
        line.prompt_width = visible_width(self.prompt);
        loop {
            let waited = time::now_ms();
            let Some(mut key) = read() else {
                return Some(line.text);
            };
            if time::now_ms() - waited < PASTE_KEY_DELAY && key != ENTER {
                // Pasting: only at the end of the line, and without a refresh.
                if line.has_room() && line.cursor == line.text.len() {
                    line.text.push(key);
                    line.cursor += 1;
                    console::write(&[key]);
                }
                continue;
            }
            if key == TAB {
                match self.complete_line(&mut line) {
                    None => return Some(line.text),
                    Some(0) => continue,
                    Some(next) => key = next,
                }
            }
            match key {
                ENTER => {
                    self.history.pop();
                    line.move_to(self, line.text.len());
                    // Leave the line as the user typed it, without the hint.
                    line.refresh(self, None, false);
                    return Some(line.text);
                }
                CTRL_C => return None,
                BACKSPACE | CTRL_H => {
                    if line.cursor > 0 {
                        line.cursor -= 1;
                        line.text.remove(line.cursor);
                        line.show(self);
                    }
                }
                CTRL_D => {
                    if line.text.is_empty() {
                        self.history.pop();
                        return None;
                    }
                    line.delete(self);
                }
                CTRL_T => {
                    if line.cursor > 0 && line.cursor < line.text.len() {
                        line.text.swap(line.cursor - 1, line.cursor);
                        if line.cursor != line.text.len() - 1 {
                            line.cursor += 1;
                        }
                        line.show(self);
                    }
                }
                CTRL_B => line.left(self),
                CTRL_F => line.right(self),
                CTRL_P => self.recall(&mut line, true),
                CTRL_N => self.recall(&mut line, false),
                CTRL_U => {
                    line.text.clear();
                    line.cursor = 0;
                    line.show(self);
                }
                CTRL_K => {
                    line.text.truncate(line.cursor);
                    line.show(self);
                }
                CTRL_A => line.move_to(self, 0),
                CTRL_E => line.move_to(self, line.text.len()),
                CTRL_L => {
                    console::write(b"\x1b[H\x1b[2J");
                    line.show(self);
                }
                CTRL_W => line.delete_word(self),
                ESC => self.escape(&mut line)?,
                _ => line.insert(self, key),
            }
        }
    }

    /// Handles the rest of an escape sequence. `None` when input ended.
    fn escape(&mut self, line: &mut Line) -> Option<()> {
        let kind = read()?;
        if kind != b'[' && kind != b'O' {
            return Some(());
        }
        match (kind, read()?) {
            (b'[', digit @ b'0'..=b'9') => {
                if read()? == b'~' && digit == b'3' {
                    line.delete(self);
                }
            }
            (b'[', b'A') => self.recall(line, true),
            (b'[', b'B') => self.recall(line, false),
            (b'[', b'C') => line.right(self),
            (b'[', b'D') => line.left(self),
            (_, b'H') => line.move_to(self, 0),
            (_, b'F') => line.move_to(self, line.text.len()),
            _ => {}
        }
        Some(())
    }

    /// Replaces the line with the previous or next history entry.
    fn recall(&mut self, line: &mut Line, previous: bool) {
        if self.history.len() <= 1 {
            return;
        }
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
        line.show(self);
    }

    /// Cycles through the completions. Returns the key that ended it, 0 if there
    /// are none, or `None` when input ended.
    fn complete_line(&mut self, line: &mut Line) -> Option<u8> {
        let choices = (self.complete)(typed(&line.text));
        if choices.is_empty() {
            console::write(b"\x07");
            return Some(0);
        }
        // One more state: the original text.
        let mut index = 0;
        loop {
            let choice = choices.get(index).copied();
            line.refresh(self, choice, true);
            match read()? {
                TAB => {
                    index = (index + 1) % (choices.len() + 1);
                    if index == choices.len() {
                        console::write(b"\x07");
                    }
                }
                ESC => {
                    if choice.is_some() {
                        line.show(self);
                    }
                    return Some(ESC);
                }
                key => {
                    if let Some(choice) = choice {
                        line.text = choice.into();
                        line.cursor = line.text.len();
                    }
                    return Some(key);
                }
            }
        }
    }
}

impl Line {
    fn has_room(&self) -> bool {
        self.text.len() < LINE_CAPACITY - 1
    }

    fn insert(&mut self, editor: &LineEditor, byte: u8) {
        if self.has_room() {
            self.text.insert(self.cursor, byte);
            self.cursor += 1;
            self.show(editor);
        }
    }
    fn delete(&mut self, editor: &LineEditor) {
        if self.cursor < self.text.len() {
            self.text.remove(self.cursor);
            self.show(editor);
        }
    }
    fn delete_word(&mut self, editor: &LineEditor) {
        let end = self.cursor;
        while self.cursor > 0 && self.text[self.cursor - 1] == b' ' {
            self.cursor -= 1;
        }
        while self.cursor > 0 && self.text[self.cursor - 1] != b' ' {
            self.cursor -= 1;
        }
        self.text.drain(self.cursor..end);
        self.show(editor);
    }
    fn move_to(&mut self, editor: &LineEditor, cursor: usize) {
        if self.cursor != cursor {
            self.cursor = cursor;
            self.show(editor);
        }
    }
    fn left(&mut self, editor: &LineEditor) {
        self.move_to(editor, self.cursor.saturating_sub(1));
    }
    fn right(&mut self, editor: &LineEditor) {
        self.move_to(editor, (self.cursor + 1).min(self.text.len()));
    }

    fn show(&mut self, editor: &LineEditor) {
        self.refresh(editor, None, true);
    }

    /// Redraws the prompt and the line, or `instead` with the cursor at its end.
    fn refresh(&mut self, editor: &LineEditor, instead: Option<&str>, hints: bool) {
        let text = instead.map_or(&self.text[..], str::as_bytes);
        let cursor = instead.map_or(self.cursor, str::len);
        let columns = self.columns;
        let used = self.prompt_width + text.len();
        let mut rows = used.div_ceil(columns);
        let row = (self.prompt_width + self.old_cursor + columns) / columns;
        let old_rows = self.max_rows;
        self.max_rows = self.max_rows.max(rows);

        // One write for everything, against flicker.
        let mut out = String::new();
        let down = |out: &mut String, count: usize, direction: char| {
            let _ = write!(out, "\x1b[{count}{direction}");
        };
        // Go to the last old row, then clear every row on the way up.
        if old_rows > row {
            down(&mut out, old_rows - row, 'B');
        }
        for _ in 1..old_rows {
            out.push_str("\r\x1b[0K\x1b[1A");
        }
        out.push_str("\r\x1b[0K");
        out.push_str(editor.prompt);
        let mut out = out.into_bytes();
        out.extend_from_slice(text);
        if hints && used < columns {
            if let Some(hint) = (editor.hint)(typed(text)) {
                // Cyan, as the C firmware sets it.
                out.extend_from_slice(b"\x1b[0;36;49m");
                out.extend_from_slice(&hint.as_bytes()[..hint.len().min(columns - used)]);
                out.extend_from_slice(b"\x1b[0m");
            }
        }
        // At the very end of a row the cursor needs the next one.
        if cursor > 0 && cursor == text.len() && (cursor + self.prompt_width).is_multiple_of(columns) {
            out.extend_from_slice(b"\n\r");
            rows += 1;
            self.max_rows = self.max_rows.max(rows);
        }
        let new_row = (self.prompt_width + cursor + columns) / columns;
        if rows > new_row {
            out.extend_from_slice(format!("\x1b[{}A", rows - new_row).as_bytes());
        }
        match (self.prompt_width + cursor) % columns {
            0 => out.push(b'\r'),
            column => out.extend_from_slice(format!("\r\x1b[{column}C").as_bytes()),
        }
        self.old_cursor = cursor;
        console::write(&out);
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

/// Asks the terminal for the cursor column.
fn cursor_column() -> Option<i32> {
    // The C code also sends the terminating NUL.
    console::write(b"\x1b[6n\0");
    console::flush();
    // The answer is ESC [ row ; column R. Some UARTs add newlines.
    let mut answer = Vec::new();
    while answer.len() < 31 {
        match read() {
            None | Some(b'R') => break,
            Some(b'\n') => {}
            Some(byte) => answer.push(byte),
        }
    }
    let answer = c_str(answer.strip_prefix(b"\x1b[")?);
    let (_, rest) = scan_int(answer)?;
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

/// Terminal width, or 80 if the terminal does not answer.
fn columns() -> usize {
    let Some(start) = cursor_column() else {
        return DEFAULT_COLUMNS;
    };
    // Go to the right margin, ask again and go back.
    console::write(b"\x1b[999C\0");
    let Some(columns) = cursor_column().filter(|columns| *columns > 0) else {
        return DEFAULT_COLUMNS;
    };
    if columns > start {
        console::write(format!("\x1b[{}D", columns - start).as_bytes());
    }
    columns as usize
}
