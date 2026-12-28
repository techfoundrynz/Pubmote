//! The command table, argument splitting and the `help` command, with the
//! behaviour of ESP-IDF's console component.
use alloc::{format, string::String, vec::Vec};
use pm_hal::{EspErr, sync::Mutex};

const MAX_ARGUMENTS: usize = 31;
/// `esp_console_run` cuts longer lines.
const MAX_LINE: usize = 2047;

/// One console command. The handler gets argv (argv[0] is the name) and returns
/// the exit code, as with `esp_console_cmd_register`.
#[derive(Clone, Copy)]
pub struct Command {
    pub command: &'static str,
    /// Commands without a text are not listed.
    pub help: Option<&'static str>,
    /// Arguments, shown behind the name.
    pub hint: Option<&'static str>,
    pub func: fn(&[&str]) -> i32,
}

static COMMANDS: Mutex<Vec<Command>> = Mutex::new(Vec::new());

/// Prints without a log prefix.
macro_rules! print {
    ($($arg:tt)*) => { pm_hal::console::print(core::format_args!($($arg)*)) };
}
pub(crate) use print;

/// Adds a command at the end of the list. A second registration moves it there.
pub fn console_register(command: Command) {
    let mut commands = COMMANDS.lock();
    commands.retain(|known| known.command != command.command);
    commands.push(command);
}
pub fn clear_commands() {
    *COMMANDS.lock() = Vec::new();
}
fn find(name: &str) -> Option<Command> {
    COMMANDS.lock().iter().find(|known| known.command == name).copied()
}

/// Names that start with `prefix`. None for an empty prefix.
pub fn completions(prefix: &str) -> Vec<&'static str> {
    let commands = COMMANDS.lock();
    let names = commands.iter().map(|known| known.command);
    names.filter(|name| !prefix.is_empty() && name.starts_with(prefix)).collect()
}
/// What to show behind a completely typed command name.
pub fn hint(name: &str) -> Option<&'static str> {
    find(name)?.hint
}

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

/// Runs one line and prints how it ended, if not well.
pub fn run(line: &str) {
    let mut end = line.len().min(MAX_LINE);
    while !line.is_char_boundary(end) {
        end -= 1;
    }
    let arguments = split_arguments(&line[..end]);
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let Some(name) = arguments.first() else {
        return;
    };
    let Some(command) = find(name) else {
        return print!("Unrecognized command\n");
    };
    let result = (command.func)(&arguments);
    if result != 0 {
        print!("Command returned non-zero error code: 0x{result:x} ({})\n", EspErr(result).name());
    }
}

pub fn register_help() {
    console_register(Command {
        command: "help",
        help: Some(
            "Print the summary of all registered commands if no arguments \
             are given, otherwise print summary of given command.",
        ),
        hint: Some("[<string>] [-v <0|1>]"),
        func: help_command,
    });
}

fn help_command(argv: &[&str]) -> i32 {
    let arguments = parse_help(&argv[1..]);
    if !arguments.errors.is_empty() {
        for error in &arguments.errors {
            print!("{}: {error}\n", argv[0]);
        }
        return 1;
    }
    // A copy, so that output does not hold up the lock.
    let commands = COMMANDS.lock().clone();
    let mut listed = commands.iter().filter(|known| known.help.is_some());
    if let Some(name) = arguments.command {
        let Some(command) = listed.find(|known| known.command == name) else {
            print!(
                "help: Unrecognized option '{name}'. Please use correct command as argument or type 'help' only to \
                 print help for all commands\n"
            );
            return 1;
        };
        print_help(command);
        return 0;
    }
    match arguments.verbose.unwrap_or(1) {
        0 => listed.for_each(|command| print!("{}{}\n\n", command.command, hint_text(command))),
        1 => listed.for_each(print_help),
        level => {
            print!("help: invalid verbose level {level}");
            return 1;
        }
    }
    0
}

/// ESP-IDF puts one space before the hint and the format string another.
fn hint_text(command: &Command) -> String {
    command.hint.map_or(" ".into(), |hint| format!("  {hint}"))
}

fn print_help(command: &Command) {
    let mut text = format!("{}{}\n  ", command.command, hint_text(command));
    wrap(command.help.unwrap_or(""), &mut text);
    if command.command == "help" {
        text.push_str("      <string>  Name of command\n");
        text.push_str(
            "  -v, --verbose=<0|1>  If specified, list console commands with given verbose level\n",
        );
    }
    print!("{text}\n");
}

/// `arg_print_formatted(2, 78)`: wraps at 77 characters and indents all lines
/// but the first by 2. Odd results for text with many newlines are the original's.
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
            Err(IntError::Invalid) => {
                self.error(format!("invalid argument \"{value}\" to option -v|--verbose=<0|1>"))
            }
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
/// C's `strtol` for a 32-bit `long`. `None` without digits.
fn strtol(text: &str, base: u32) -> Option<(i32, &str)> {
    let (negative, mut digits) = strip_sign(text.trim_start_matches(is_space));
    if base == 16 && digits.get(..2).is_some_and(|start| start.eq_ignore_ascii_case("0x")) {
        digits = &digits[2..];
    }
    let end = digits.find(|c: char| !c.is_digit(base)).unwrap_or(digits.len());
    let value = digits[..end].chars().filter_map(|c| c.to_digit(base)).try_fold(0i64, |sum, digit| {
        Some(sum * base as i64 + digit as i64).filter(|sum| *sum <= 1 << 31)
    });
    let limit = if negative { i32::MIN } else { i32::MAX };
    let value = value.map_or(limit as i64, |value| if negative { -value } else { value });
    (end > 0).then_some((value.clamp(i32::MIN as i64, i32::MAX as i64) as i32, &digits[end..]))
}
