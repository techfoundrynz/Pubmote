//! `remote::line_editor` and `remote::command_line` against sessions recorded
//! with the console component of ESP-IDF (`rust/tests/tools/gen_console_golden.sh`).
use pm_app::remote::{
    command_line::*,
    line_editor::LineEditor,
};
use pm_hal::{console, fake};

const GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/golden/console/");

fn unhex(text: &str) -> Vec<u8> {
    let text = if text == "-" { "" } else { text };
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap()).collect()
}
fn leak(bytes: Vec<u8>) -> &'static str {
    Box::leak(String::from_utf8(bytes).unwrap().into_boxed_str())
}
fn show(argv: &[&str]) -> i32 {
    for (i, argument) in argv.iter().enumerate() {
        console::print(format_args!("{i}[{argument}]"));
    }
    console::write(b"\n");
    match argv.len() {
        1 => 0,
        2 => 1,
        _ => -1,
    }
}
/// The commands of the C firmware plus those of `gen_console_input.py`.
fn register() {
    let add = |command, help| console_register(Command { command, help, hint: None, func: show });
    register_help();
    for line in std::fs::read_to_string(format!("{GOLDEN}commands.txt")).unwrap().lines() {
        let (name, help) = line.split_once(' ').unwrap();
        add(leak(name.into()), Some(leak(unhex(help))));
    }
    add("wrap", Some(leak(format!("{}{} tail", "word ".repeat(40), "x".repeat(100)).into())));
    add("lines", Some("first\n\nsecond line that is long enough to be wrapped somewhere near the right margin\n  end\n"));
    add("empty", Some(""));
    add("hidden", None);
    register_help();
}

#[test]
fn sessions_match_esp_idf() {
    let _g = fake::start();
    register();
    let (mut sessions, mut splits) = (0, 0);
    for line in std::fs::read_to_string(format!("{GOLDEN}sessions.txt")).unwrap().lines() {
        let fields: Vec<&str> = line.split(' ').collect();
        let input = unhex(fields[fields.len() - 2]);
        let expected = unhex(fields[fields.len() - 1]);
        let output = if fields[0] == "a" {
            splits += 1;
            let line = String::from_utf8(input.clone()).unwrap();
            // An empty line is stored as one NUL.
            split_arguments(line.trim_matches('\0')).iter().map(|a| format!("{a}\n")).collect::<String>().into_bytes()
        } else {
            sessions += 1;
            let dumb = fields[0] == "r";
            fake::console::reset();
            console::install().unwrap();
            fake::console::set_key_delay(if dumb { 0 } else { fields[1].parse().unwrap() });
            fake::console::send_bytes(&input);
            fake::console::end_input();
            let prompt = if dumb { "pubconsole> " } else { "\x1b[0;32mpubconsole> \x1b[0m" };
            let mut editor = LineEditor::new(prompt, dumb, completions, hint);
            while fake::console::input_left() > 0 {
                if let Some(line) = editor.read_line() {
                    editor.add_history(line.as_bytes());
                    run(&line);
                }
            }
            fake::console::take_output()
        };
        // The recorded sessions start with the banner of the console task.
        let start = expected.len().saturating_sub(output.len());
        let (banner, rest) = if fields[0] == "a" { (&[][..], &expected[..]) } else { expected.split_at(start) };
        assert!(banner.is_empty() || banner.starts_with(b"\r\nType 'help'"), "{}", String::from_utf8_lossy(&input));
        assert_eq!(
            String::from_utf8_lossy(&output),
            String::from_utf8_lossy(rest),
            "line {} of sessions.txt, input {:?}",
            sessions + splits,
            String::from_utf8_lossy(&input)
        );
        assert!(fields[0] == "a" || banner.ends_with(b"auto-complete.\r\n") || banner.ends_with(b"instead.\r\n"));
    }
    assert!(sessions > 150 && splits > 300);
    clear_commands();
}

#[test]
fn numbers_saturate_like_a_32_bit_long() {
    let _g = fake::start();
    register_help();
    for (line, expected) in [
        ("help -v 99999999999", "help: invalid verbose level 2147483647"),
        ("help -v -99999999999", "help: invalid verbose level -2147483648"),
        ("help -v 9999999KB", "help: integer overflow at option -v|--verbose=<0|1> (9999999KB is too large)\n"),
    ] {
        run(line);
        let output = String::from_utf8(fake::console::take_output()).unwrap();
        assert_eq!(output, format!("{expected}Command returned non-zero error code: 0x1 (ERROR)\n"));
    }
    clear_commands();
}
