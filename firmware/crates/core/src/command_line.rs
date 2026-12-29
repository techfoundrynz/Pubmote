//! The command table, argument splitting and the `help` command, with the
//! behaviour of ESP-IDF's console component.
use crate::line_editor::Names;
use alloc::{format, string::String, vec::Vec};

const MAX_ARGUMENTS: usize = 31;

/// One console command. `F` is the type of its function.
#[derive(Clone, Copy)]
pub struct Command<F> {
    pub command: &'static str,
    /// Commands without a text are not listed.
    pub help: Option<&'static str>,
    /// Arguments, shown behind the name.
    pub hint: Option<&'static str>,
    pub func: F,
}

/// All commands, in the order of `help`.
pub struct Commands<F>(pub Vec<Command<F>>);

impl<F> Commands<F> {
    pub fn find(&self, name: &str) -> Option<&Command<F>> {
        self.0.iter().find(|known| known.command == name)
    }

    /// Text and exit code of `help`. `argv` includes the name.
    pub fn help(&self, argv: &[&str]) -> (String, i32) {
        let mut text = String::new();
        let arguments = parse_help(&argv[1..]);
        if !arguments.errors.is_empty() {
            for error in &arguments.errors {
                text += &format!("{}: {error}\n", argv[0]);
            }
            return (text, 1);
        }
        let mut listed = self.0.iter().filter(|known| known.help.is_some());
        if let Some(name) = arguments.command {
            return match listed.find(|known| known.command == name) {
                Some(command) => {
                    describe(command, &mut text);
                    (text, 0)
                }
                None => {
                    text = format!(
                        "help: Unrecognized option '{name}'. Please use correct command as argument or type 'help' only \
                         to print help for all commands\n"
                    );
                    (text, 1)
                }
            };
        }
        match arguments.verbose.unwrap_or(1) {
            0 => listed.for_each(|command| text += &format!("{}{}\n\n", command.command, hint_text(command))),
            1 => listed.for_each(|command| describe(command, &mut text)),
            level => return (format!("help: invalid verbose level {level}"), 1),
        }
        (text, 0)
    }
}
impl<F> Names for Commands<F> {
    /// None for an empty prefix.
    fn complete(&self, prefix: &str) -> Vec<&'static str> {
        let names = self.0.iter().map(|known| known.command);
        names.filter(|name| !prefix.is_empty() && name.starts_with(prefix)).collect()
    }
    fn hint(&self, name: &str) -> Option<&'static str> {
        self.find(name)?.hint
    }
}

pub const HELP_TEXT: &str = "Print the summary of all registered commands if no arguments \
                             are given, otherwise print summary of given command.";
pub const HELP_HINT: &str = "[<string>] [-v <0|1>]";

/// Splits a line at spaces. Quotes group words, a backslash keeps the next
/// quote, space or backslash. Text after the 31st argument is dropped.
pub fn split_arguments(line: &str) -> Vec<String> {
    #[derive(PartialEq)]
    enum State {
        Space,
        Plain,
        Quoted,
    }
    let mut arguments: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut state = State::Space;
    let mut chars = line.chars();
    while arguments.len() < MAX_ARGUMENTS {
        let Some(c) = chars.next() else {
            break;
        };
        match (c, &state) {
            (' ', State::Space) => {}
            ('"', State::Space) => state = State::Quoted,
            ('"', State::Quoted) | (' ', State::Plain) => {
                arguments.push(core::mem::take(&mut current));
                state = State::Space;
            }
            ('\\', _) => {
                if state == State::Space {
                    state = State::Plain;
                }
                // An unknown escape is dropped, with its backslash.
                current.extend(chars.next().filter(|c| matches!(c, '\\' | '"' | ' ')));
            }
            _ => {
                if state == State::Space {
                    state = State::Plain;
                }
                current.push(c);
            }
        }
    }
    if state != State::Space && arguments.len() < MAX_ARGUMENTS {
        arguments.push(current);
    }
    arguments
}

/// Two spaces before the hint, as in ESP-IDF's console.
fn hint_text<F>(command: &Command<F>) -> String {
    command.hint.map_or(" ".into(), |hint| format!("  {hint}"))
}

fn describe<F>(command: &Command<F>, text: &mut String) {
    *text += &format!("{}{}\n  ", command.command, hint_text(command));
    wrap(command.help.unwrap_or(""), text);
    if command.command == "help" {
        text.push_str("      <string>  Name of command\n");
        text.push_str("  -v, --verbose=<0|1>  If specified, list console commands with given verbose level\n");
    }
    text.push('\n');
}

/// Wraps at 77 characters and indents all lines but the first by 2. The result is odd for text with many newlines,
/// but it is what ESP-IDF's console prints.
fn wrap(text: &str, out: &mut String) {
    const WIDTH: usize = 77;
    let bytes = text.as_bytes();
    let space = |at: usize| bytes.get(at).is_some_and(|b| matches!(b, b' ' | b'\t'..=b'\r'));
    let newline = |at: usize| bytes.get(at) == Some(&b'\n');
    let mut start = 0;
    let mut end = bytes.len();
    while end > start {
        while space(start) && !newline(start) {
            start += 1;
        }
        if end - start > WIDTH {
            end = start + WIDTH;
            while end > start && !space(end) {
                end -= 1;
            }
            if end == start {
                // One long word: break it.
                end = start + WIDTH;
            } else {
                while end > start && space(end) && !newline(start) {
                    end -= 1;
                }
                end += 1;
            }
        }
        while start < end {
            start += 1;
            if newline(start - 1) {
                break;
            }
            out.push(bytes[start - 1] as char);
        }
        out.push('\n');
        if end < bytes.len() {
            out.push_str("  ");
            end = bytes.len();
        }
    }
}

#[derive(Default)]
struct HelpArguments<'a> {
    command: Option<&'a str>,
    verbose: Option<i32>,
    errors: Vec<String>,
}
impl HelpArguments<'_> {
    /// At most two errors are shown.
    fn error(&mut self, text: String) {
        if self.errors.len() < 2 {
            self.errors.push(text);
        } else {
            self.errors[1] = "too many errors to display".into();
        }
    }
    fn verbose(&mut self, value: &str) {
        if self.verbose.is_some() {
            return self.error(format!("excess option -v|--verbose={value}"));
        }
        match parse_int(value) {
            Ok(level) => self.verbose = Some(level),
            Err(IntError::Invalid) => self.error(format!("invalid argument \"{value}\" to option -v|--verbose=<0|1>")),
            Err(IntError::Overflow) => {
                self.error(format!("integer overflow at option -v|--verbose=<0|1> ({value} is too large)"))
            }
        }
    }
}

/// `getopt_long` and argtable3 for `[<string>] [-v|--verbose=<0|1>]`.
fn parse_help<'a>(arguments: &[&'a str]) -> HelpArguments<'a> {
    let mut parsed = HelpArguments::default();
    let mut words = Vec::new();
    let mut rest = arguments.iter().copied();
    while let Some(argument) = rest.next() {
        if argument == "--" {
            words.extend(rest.by_ref());
        } else if let Some(option) = argument.strip_prefix("--") {
            let (name, value) = option.split_once('=').map_or((option, None), |(name, value)| (name, Some(value)));
            // Any unique prefix will do.
            if !"verbose".starts_with(name) {
                parsed.error(format!("invalid option \"{argument}\""));
                continue;
            }
            match value.or_else(|| rest.next()) {
                None => parsed.error(format!("option \"{argument}\" requires an argument")),
                Some(value) => {
                    if value.is_empty() {
                        let last = if option.contains('=') { argument } else { value };
                        parsed.error(format!("option \"{last}\" requires an argument"));
                    }
                    parsed.verbose(value);
                }
            }
        } else if argument.len() > 1 && argument.starts_with('-') {
            for (at, letter) in argument.char_indices().skip(1) {
                if letter != 'v' {
                    parsed.error(format!("invalid option \"-{letter}\""));
                    continue;
                }
                match Some(&argument[at + 1..]).filter(|value| !value.is_empty()).or_else(|| rest.next()) {
                    None => parsed.error(format!("option \"{argument}\" requires an argument")),
                    Some(value) => parsed.verbose(value),
                }
                break;
            }
        } else {
            words.push(argument);
        }
    }
    for (index, word) in words.iter().enumerate() {
        match index {
            0 => parsed.command = Some(word),
            1 => parsed.error(format!("excess option {word}")),
            _ => parsed.error(format!("unexpected argument \"{word}\"")),
        }
    }
    parsed
}

enum IntError {
    Invalid,
    Overflow,
}

/// argtable3 integers: decimal, `0x`, `0o` or `0b`, with a KB, MB or GB suffix.
fn parse_int(text: &str) -> Result<i32, IntError> {
    let (value, suffix) = [("0X", 16), ("0O", 8), ("0B", 2)]
        .into_iter()
        .find_map(|(prefix, base)| {
            let text = text.trim_start_matches(is_space);
            let (negative, digits) = strip_sign(text);
            let digits = digits.get(..2).filter(|start| start.eq_ignore_ascii_case(prefix)).map(|_| &digits[2..])?;
            let (value, suffix) = strtol(digits, base)?;
            Some((if negative { value.wrapping_neg() } else { value }, suffix))
        })
        .or_else(|| strtol(text, 10))
        .ok_or(IntError::Invalid)?;
    let suffix = suffix.trim_end_matches(is_space);
    let factor = match suffix {
        "" => 1,
        _ if suffix.eq_ignore_ascii_case("KB") => 1024,
        _ if suffix.eq_ignore_ascii_case("MB") => 1024 * 1024,
        _ if suffix.eq_ignore_ascii_case("GB") => 1024 * 1024 * 1024,
        _ => return Err(IntError::Invalid),
    };
    if value > i32::MAX / factor || value < i32::MIN / factor {
        return Err(IntError::Overflow);
    }
    Ok(value * factor)
}
fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t'..='\r')
}
fn strip_sign(text: &str) -> (bool, &str) {
    match text.as_bytes().first() {
        Some(b'-') => (true, &text[1..]),
        Some(b'+') => (false, &text[1..]),
        _ => (false, text),
    }
}
/// Like `strtol` with a 32-bit `long`: too large numbers become the limit. `None` without digits.
fn strtol(text: &str, base: u32) -> Option<(i32, &str)> {
    let (negative, mut digits) = strip_sign(text.trim_start_matches(is_space));
    if base == 16 && digits.get(..2).is_some_and(|start| start.eq_ignore_ascii_case("0x")) {
        digits = &digits[2..];
    }
    let end = digits.find(|c: char| !c.is_digit(base)).unwrap_or(digits.len());
    let value = digits[..end]
        .chars()
        .filter_map(|c| c.to_digit(base))
        .try_fold(0i64, |sum, digit| Some(sum * base as i64 + digit as i64).filter(|sum| *sum <= 1 << 31));
    let limit = if negative { i32::MIN } else { i32::MAX };
    let value = value.map_or(limit as i64, |value| if negative { -value } else { value });
    (end > 0).then_some((value.clamp(i32::MIN as i64, i32::MAX as i64) as i32, &digits[end..]))
}
