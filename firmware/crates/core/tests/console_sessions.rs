//! `line_editor` and `command_line` against sessions recorded with the console
//! component of ESP-IDF (`firmware/tests/tools/gen_console_golden.sh`).
use pm_core::{command_line::*, line_editor::*};

const GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/golden/console/");

fn unhex(text: &str) -> Vec<u8> {
    let text = if text == "-" { "" } else { text };
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap()).collect()
}
fn leak(bytes: Vec<u8>) -> &'static str {
    Box::leak(String::from_utf8(bytes).unwrap().into_boxed_str())
}
/// The test command of `gen_console_golden.c`: prints its arguments.
fn show(argv: &[&str]) -> (String, i32) {
    let text = argv.iter().enumerate().map(|(i, argument)| format!("{i}[{argument}]")).collect::<String>() + "\n";
    let result = match argv.len() {
        1 => 0,
        2 => 1,
        _ => -1,
    };
    (text, result)
}
/// The commands of the C firmware plus those of `gen_console_input.py`.
fn commands() -> Commands<()> {
    let mut list = Vec::new();
    let mut add = |command, help, hint| list.push(Command { command, help, hint, func: () });
    for line in std::fs::read_to_string(format!("{GOLDEN}commands.txt")).unwrap().lines() {
        let (name, help) = line.split_once(' ').unwrap();
        add(leak(name.into()), Some(leak(unhex(help))), None);
    }
    add("wrap", Some(leak(format!("{}{} tail", "word ".repeat(40), "x".repeat(100)).into())), None);
    let lines = "first\n\nsecond line that is long enough to be wrapped somewhere near the right margin\n  end\n";
    add("lines", Some(lines), None);
    add("empty", Some(""), None);
    add("hidden", None, None);
    add("help", Some(HELP_TEXT), Some(HELP_HINT));
    Commands(list)
}
/// What the console prints for one line.
fn run(commands: &Commands<()>, line: &str) -> String {
    let argv = split_arguments(line);
    let argv: Vec<&str> = argv.iter().map(String::as_str).collect();
    let Some(name) = argv.first() else {
        return String::new();
    };
    let (mut text, result) = match commands.find(name) {
        None => return "Unrecognized command\n".into(),
        Some(_) if *name == "help" => commands.help(&argv),
        Some(_) => show(&argv),
    };
    if result != 0 {
        let name = if result == -1 { "ESP_FAIL" } else { "ERROR" };
        text += &format!("Command returned non-zero error code: 0x{result:x} ({name})\n");
    }
    text
}

#[test]
fn sessions_match_esp_idf() {
    let commands = commands();
    let (mut sessions, mut splits) = (0, 0);
    for (number, line) in std::fs::read_to_string(format!("{GOLDEN}sessions.txt")).unwrap().lines().enumerate() {
        let fields: Vec<&str> = line.split(' ').collect();
        let input = unhex(fields[fields.len() - 2]);
        let expected = unhex(fields[fields.len() - 1]);
        let context = format!("line {} of sessions.txt, input {:?}", number + 1, String::from_utf8_lossy(&input));
        if fields[0] == "a" {
            // ESP-IDF cuts a UTF-8 character after a backslash in half. The editor
            // lets no such characters through, so this cannot be reached.
            let Ok(expected) = String::from_utf8(expected) else {
                continue;
            };
            splits += 1;
            let line = String::from_utf8(input).unwrap();
            // An empty line is stored as one NUL.
            let output: String = split_arguments(line.trim_matches('\0')).iter().map(|a| format!("{a}\n")).collect();
            assert_eq!(output, expected, "{context}");
            continue;
        }
        sessions += 1;
        let dumb = fields[0] == "r";
        let waited_ms = if dumb { 0 } else { fields[1].parse().unwrap() };
        let mut editor = LineEditor::new(if dumb { "pubconsole> " } else { "\x1b[0;32mpubconsole> \x1b[0m" }, dumb);
        // The recording starts with the banner of the console task.
        let banner: &[u8] = if dumb { b"Putty instead.\r\n" } else { b"auto-complete.\r\n" };
        let start = expected.windows(banner.len()).position(|w| w == banner).unwrap() + banner.len();
        let mut output = Vec::new();
        let mut finished = true;
        for byte in input {
            if finished {
                editor.start();
            }
            let event = editor.key(if byte == b'\r' { b'\n' } else { byte }, waited_ms, &commands);
            output.extend(editor.take_output());
            finished = event != Event::Editing;
            if let Event::Line(line) = event {
                editor.add_history(line.as_bytes());
                output.extend(run(&commands, &line).bytes());
            }
        }
        let mut expected = &expected[start..];
        if !finished {
            // Here the recording ends with the reaction to a lost terminal.
            assert!(expected.len() > output.len(), "{context}");
            expected = &expected[..output.len()];
        }
        assert_eq!(String::from_utf8_lossy(&output), String::from_utf8_lossy(expected), "{context}");
    }
    assert!(sessions > 180 && splits > 200, "{sessions} {splits}");
}

#[test]
fn numbers_saturate_like_a_32_bit_long() {
    let commands = commands();
    for (line, expected) in [
        ("help -v 99999999999", "help: invalid verbose level 2147483647"),
        ("help -v -99999999999", "help: invalid verbose level -2147483648"),
        ("help -v 9999999KB", "help: integer overflow at option -v|--verbose=<0|1> (9999999KB is too large)\n"),
    ] {
        let expected = format!("{expected}Command returned non-zero error code: 0x1 (ERROR)\n");
        assert_eq!(run(&commands, line), expected);
    }
}

#[test]
fn probe_waits_for_four_bytes_from_escape_on() {
    for (answer, known) in [("\x1b[0n", true), ("ab\x1b[3n", true), ("\x1b[0", false), ("0n", false), ("", false)] {
        let mut read = 0;
        assert_eq!(answer.bytes().any(|byte| probe_answered(&mut read, byte)), known, "{answer:?}");
    }
}
