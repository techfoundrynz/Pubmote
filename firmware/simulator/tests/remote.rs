//! Runs the whole firmware as `remote` does, on the real clock: the scripts are what a person would do.
use pm_board as board;
use pm_simulator_link::{ASLEEP, Picture, RESTART};
use std::{
    io::Write,
    net::TcpStream,
    path::PathBuf,
    process::{Child, Command},
    sync::{PoisonError, RwLock, RwLockReadGuard, mpsc},
    time::Duration,
};

/// The tests share the computer. One that needs all of it, because it draws a lot, takes the lock for writing.
static COMPUTER: RwLock<()> = RwLock::new(());

/// A place for the state and pictures of one test.
struct Remote(PathBuf, #[allow(dead_code, reason = "only held")] Option<RwLockReadGuard<'static, ()>>);
struct Run {
    code: Option<i32>,
    output: String,
}
impl Remote {
    fn new(test: &str) -> Self {
        let shared = COMPUTER.read().unwrap_or_else(PoisonError::into_inner);
        Remote(Self::directory(test), Some(shared))
    }
    fn directory(test: &str) -> PathBuf {
        let directory = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(test);
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        directory
    }
    fn run(&self, options: &[&str], script: &str) -> Run {
        std::fs::write(self.0.join("script"), format!("{script}\nquit\n")).unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_remote"));
        command.current_dir(&self.0).args(["--state", "state", "--script", "script"]).args(options);
        let result = command.stdin(std::process::Stdio::null()).output().unwrap();
        let output = [result.stdout, result.stderr].concat();
        let output = String::from_utf8_lossy(&output).into_owned();
        std::fs::write(self.0.join("log"), &output).unwrap();
        assert!(!output.contains("panicked"), "{output}");
        Run { code: result.status.code(), output }
    }
    fn picture(&self, name: &str) -> Vec<u8> {
        std::fs::read(self.0.join(name)).unwrap()
    }
}
impl Run {
    #[track_caller]
    fn logged(&self, text: &str) {
        assert!(self.output.contains(text), "no \"{text}\" in\n{}", self.output);
    }
    /// The answers to `status`: name and value in turn.
    fn status(&self, number: usize) -> impl Fn(&str) -> String {
        let line = self.output.lines().filter_map(|line| line.strip_prefix("status: ")).nth(number);
        let words: Vec<String> = line.expect("no status").split(' ').map(String::from).collect();
        move |name| words[words.iter().position(|word| word == name).unwrap() + 1].clone()
    }
}

#[test]
fn stick_and_button_reach_the_board_until_the_link_breaks() {
    let run = Remote::new("ride").run(
        &[],
        "wait 2500\nstick 0 1\nwait 250\nstatus\nstick 0 -1\nwait 250\nstatus\nstick 0 0\nbutton down\nwait 250\nstatus\n\
         button up\nwait 250\nstatus\nconnected off\nwait 1500\nstatus\nconnected on\nwait 2000\nstatus",
    );
    assert_eq!(run.code, Some(0));
    run.logged("Receiver API version: 2");
    let stick = board::JOYSTICK_Y.is_some();
    for (number, (y, button)) in [(1.0, false), (-1.0, false), (0.0, true), (0.0, false)].into_iter().enumerate() {
        let status = run.status(number);
        assert_eq!(status("connected"), "true");
        assert_eq!(status("y").parse::<f32>().unwrap(), if stick { y } else { 0.0 }, "{number}");
        assert_eq!(status("button"), button.to_string(), "{number}");
    }
    assert_eq!(run.status(4)("connected"), "false");
    assert_eq!(run.status(5)("connected"), "true");
    run.logged("CONNECTED -> RECONNECTING");
    run.logged("RECONNECTING -> CONNECTED");
}

#[test]
fn the_other_buttons_open_the_menu_and_select() {
    let with_role = |role: i32| {
        board::EXTRA_BUTTONS.iter().position(|button| button.is_some_and(|button| button.roles == [role, 0, 0, 0]))
    };
    let press = |index: usize| format!("button{0} down\nwait 120\nbutton{0} up\nwait 1000\n", index + 2);
    let (menu, select) = (with_role(1), with_role(4));
    let remote = Remote::new("buttons");
    let open = menu.map_or("screen menu\nwait 1000\n".into(), press);
    if menu.is_some() {
        // In the menu, the stick does not reach the board.
        let run = remote.run(&[], &format!("wait 2500\n{open}stick 0 1\nwait 300\nstatus"));
        assert_eq!((run.status(0)("y"), run.status(0)("button")), ("0.00".into(), "false".into()));
    }
    if let Some(select) = select {
        // The menu starts at "Disconnect". The first press only shows that.
        let run = remote.run(&[], &format!("wait 2500\nstatus\n{open}{0}{0}status", press(select)));
        assert_eq!([0, 1].map(|number| run.status(number)("connected")), ["true", "false"]);
    }
}

#[test]
fn a_new_remote_pairs_and_remembers_the_board() {
    let remote = Remote::new("pairing");
    // The welcome dialog covers the pages, but the pairing goes on below it.
    let run = remote.run(
        &["--new"],
        "wait 1500\nstatus\nscreen pairing\nwait 500\npair 4711\nwait 1000\naccept\nwait 2500\nstatus",
    );
    assert_eq!(run.status(0)("paired"), "false");
    assert_eq!(run.status(1)("paired"), "true");
    run.logged("Pairing data saved successfully.");
    let run = remote.run(&[], "wait 2500\nstatus");
    assert_eq!((run.status(0)("paired"), run.status(0)("connected")), ("true".into(), "true".into()));
}

#[test]
fn a_rejected_remote_stays_unpaired() {
    let remote = Remote::new("rejected");
    let run =
        remote.run(&["--new"], "wait 1500\nscreen pairing\nwait 500\npair 4711\nwait 1000\nreject\nwait 1500\nstatus");
    assert_eq!(run.status(0)("paired"), "false");
}

#[test]
fn a_long_press_switches_off_only_a_stopped_board() {
    let remote = Remote::new("sleep");
    let hold = "button down\nwait 3500\nbutton up\nwait 3000";
    let run = remote.run(&[], &format!("wait 2500\n{hold}\nstatus"));
    assert_eq!(run.code, Some(0));
    run.logged("Power button long press hold detected. Ignoring.");
    let run = remote.run(&[], &format!("wait 2500\nleft-pad off\nright-pad off\nwait 500\n{hold}"));
    assert_eq!(run.code, Some(ASLEEP));
    run.logged("Entering deep sleep mode");
    let run = remote.run(&["--woken", "button"], "wait 2500\nstatus");
    run.logged("ULP wake-button hold: confirmed");
    assert_eq!(run.status(0)("connected"), "true");
}

#[test]
fn the_console_changes_settings_that_survive_a_restart() {
    let remote = Remote::new("console");
    let save = r#"console save_settings "{\"auto_off_time\":3}" a1"#;
    let run = remote.run(&["--console"], &format!("wait 2500\n{save}\nwait 1000\nconsole reboot\nwait 2000"));
    assert_eq!(run.code, Some(RESTART));
    run.logged(r#""id":"a1""#);
    let run = remote.run(&["--console"], "wait 2500\nconsole settings b2\nwait 1000");
    let answer = run.output.lines().find(|line| line.contains(r#""id":"b2""#)).expect("no settings");
    assert!(answer.contains(r#""auto_off_time":3"#), "{answer}");
}

#[test]
fn wi_fi_takes_the_radio_and_gives_it_back() {
    let remote = Remote::new("wi-fi");
    let save = r#"console save_settings "{\"wifi_ssid\":\"Workshop\",\"wifi_password\":\"pubmote-1234\"}" a1"#;
    // The button at the bottom. Its size follows the width of the panel.
    let button = board::VER_RES - board::HOR_RES * 12 / 100;
    let next = format!("touch {} {button}\nwait 120\nrelease", board::HOR_RES / 2);
    let script = format!(
        "wait 2500\n{save}\nwait 500\nscreen update\nwait 1000\n{next}\nwait 5000\nstatus\nscreenshot update.png\n\
         screen stats\nwait 3000\nstatus"
    );
    let run = remote.run(&["--console"], &script);
    run.logged("Successfully connected to WiFi network: Workshop");
    run.logged("CONNECTED -> DISCONNECTED");
    if board::BUZZER_ENABLED || board::HAPTIC_ENABLED {
        run.logged("Connection alert: DISCONNECTED");
        run.logged("Connection alert: CONNECTED");
    }
    // The board heard nothing while Wi-Fi had the radio.
    assert_eq!((run.status(0)("connected"), run.status(1)("connected")), ("false".into(), "true".into()));
}

#[test]
fn a_game_runs() {
    let _alone = COMPUTER.write().unwrap_or_else(PoisonError::into_inner);
    let remote = Remote(Remote::directory("game"), None);
    let touch = format!("touch {} {}\nwait 120\nrelease", board::HOR_RES / 2, 13 * board::HOR_RES / 47);
    // Several pictures, because the clock is the real one and a busy computer draws late.
    let game = "wait 1000\nscreenshot a.png\nwait 1000\nscreenshot b.png\nwait 1000\nscreenshot c.png";
    let more = game.replace("a.png", "d.png").replace("b.png", "e.png").replace("c.png", "f.png");
    let list = "wait 1500\nscreen games\nwait 1500\nscreenshot list.png";
    remote.run(&[], &format!("{list}\n{touch}\n{game}\n{touch}\n{more}"));
    let list = remote.picture("list.png");
    let game = ["a.png", "b.png", "c.png", "d.png", "e.png", "f.png"].map(|name| remote.picture(name));
    assert!(game[2] != list, "the game did not start");
    assert!(game.iter().any(|picture| *picture != game[2] && *picture != list), "the game stands still");
}

/// A remote with a window: its process, the connection, and its pictures.
fn connect(remote: &Remote, options: &[&str]) -> (Child, TcpStream, mpsc::Receiver<Picture>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let mut command = Command::new(env!("CARGO_BIN_EXE_remote"));
    command.args(["--state", "state", "--connect", &address]).args(options).current_dir(&remote.0);
    let child = command.spawn().unwrap();
    let (stream, _) = listener.accept().unwrap();
    let mut input = std::io::BufReader::new(stream.try_clone().unwrap());
    // Always read: a remote that cannot send its pictures takes no commands.
    let (sender, pictures) = mpsc::channel();
    std::thread::spawn(move || {
        while let Ok(picture) = Picture::read(&mut input)
            && sender.send(picture).is_ok()
        {}
    });
    (child, stream, pictures)
}

/// The next picture that fits.
fn next(pictures: &mpsc::Receiver<Picture>, wanted: fn(&Picture) -> bool) -> Picture {
    let read = || pictures.recv_timeout(Duration::from_secs(20)).expect("no picture");
    std::iter::repeat_with(read).find(wanted).unwrap()
}

fn mostly(picture: &Picture, color: u16) -> bool {
    picture.pixels.iter().filter(|pixel| **pixel == color).count() > picture.pixels.len() / 2
}

#[test]
fn a_changed_game_starts_again_and_a_killed_remote_keeps_the_high_score() {
    let remote = Remote::new("changed-game");
    let games = remote.0.join("games");
    std::fs::create_dir(&games).unwrap();
    let write = |color: &str| {
        let game = format!(
            "-- pubmote-game {{\"api\":1,\"id\":\"probe\",\"title\":\"Probe\",\"version\":\"1\"}}\n\
             local color = {color}\n\
             function init(best) if best == 7 then color = 0x0000FF end game.save_score(7) end\n\
             function update() end function event() end\n\
             function draw() game.rect(0, 0, 100, 100, color) end\n"
        );
        std::fs::write(games.join("probe.lua"), game).unwrap();
    };
    let start = |stream: &mut TcpStream| {
        std::thread::sleep(Duration::from_millis(1500));
        writeln!(stream, "screen games").unwrap();
        std::thread::sleep(Duration::from_millis(1500));
        writeln!(stream, "touch {} {}", board::HOR_RES / 2, 13 * board::HOR_RES / 47).unwrap();
        std::thread::sleep(Duration::from_millis(120));
        writeln!(stream, "release").unwrap();
    };
    write("0xFF0000");
    let (mut child, mut stream, pictures) = connect(&remote, &["--games", "games"]);
    start(&mut stream);
    next(&pictures, |p| mostly(p, 0xF800));
    write("0x00FF00");
    next(&pictures, |p| mostly(p, 0x07E0));
    writeln!(stream, "screen games").unwrap();
    next(&pictures, |p| !mostly(p, 0x07E0));
    std::thread::sleep(Duration::from_secs(2));
    child.kill().unwrap();
    child.wait().unwrap();

    let (mut child, mut stream, pictures) = connect(&remote, &["--games", "games"]);
    start(&mut stream);
    next(&pictures, |p| mostly(p, 0x001F));
    child.kill().unwrap();
    child.wait().unwrap();
}

/// What the window does: commands in one direction, pictures in the other.
#[test]
fn a_connected_window_gets_pictures_and_sends_commands() {
    let remote = Remote::new("window");
    let (mut child, mut stream, pictures) = connect(&remote, &[]);
    let picture = next(&pictures, |p| p.on && p.pixels.iter().any(|pixel| *pixel != 0));
    assert_eq!((picture.width as i32, picture.height as i32), (board::HOR_RES, board::VER_RES));
    // The first picture of the test page is all red.
    writeln!(stream, "screen display-test").unwrap();
    next(&pictures, |p| mostly(p, 0xF800));
    stream.shutdown(std::net::Shutdown::Both).unwrap();
    assert_eq!(child.wait().unwrap().code(), Some(0));
    assert!(remote.0.join("state/nvs.bin").exists());
}
