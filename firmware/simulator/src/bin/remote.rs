//! The firmware as a program on a computer: all of its tasks, on the real clock, with simulated chips.
//!
//! ```text
//! remote [--new] [--state <directory>] [--script <file>] [--connect <address>] [--woken button|charger] [--console]
//!        [--games <directory>] [--pet <file>]
//! ```
//! Commands (see `commands.rs`) come from the script and from the connection, which also gets the pictures.
//! The log goes to the standard output. With `--console` the firmware's console is there too, and it reads the
//! standard input as the USB port of the remote.
//!
//! The first start is that of a calibrated remote that is paired with the simulated board, or with `--new` that
//! of a remote from the factory. `--state` keeps the settings, high scores and the pairing for the next start.
//! The games are the ones in `fs/games` of the repository, or in the directory of `--games`.
//! `--pet` installs a pet, see docs/pets.md.
use pm_hal::{fake, sleep::DeepSleep, system::Restarted, time::now_ms};
use pm_simulator::{
    access_point,
    commands::Command,
    firmware::{self, Games},
    hardware,
    receiver::{Pairing, Receiver},
    simulation::Simulation,
};
use pm_simulator_link::{ASLEEP, RESTART};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    path::PathBuf,
    process::exit,
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicI32, Ordering::SeqCst},
        mpsc,
    },
    time::{Duration, Instant},
};

static STATE: Mutex<Option<PathBuf>> = Mutex::new(None);
/// The code that the board shares with the remote, or -1 if they are not paired.
static CODE: AtomicI32 = AtomicI32::new(-1);
/// Any number will do.
const FIRST_CODE: i32 = 1234;

fn state_file(name: &str) -> Option<PathBuf> {
    Some(STATE.lock().unwrap().as_ref()?.join(name))
}
/// The settings of the remote and the code of the board, as they are in the files.
type Saved = Option<(Vec<u8>, i32)>;
static SAVED: Mutex<Saved> = Mutex::new(None);

/// Keeps the settings of the remote and the pairing of the board for the next start, if they changed.
/// Before the program ends, hold the result: then no other thread is in the middle of a file.
fn save_state() -> MutexGuard<'static, Saved> {
    let mut saved = SAVED.lock().unwrap();
    let now = (fake::nvs::image(), CODE.load(SeqCst));
    if saved.as_ref() == Some(&now) {
        return saved;
    }
    let write = |name, data: &[u8]| {
        let Some(path) = state_file(name) else { return Ok(()) };
        std::fs::create_dir_all(path.parent().unwrap())?;
        std::fs::write(path, data)
    };
    let result = write("nvs.bin", &now.0).and_then(|()| write("board.txt", now.1.to_string().as_bytes()));
    if let Err(error) = result {
        eprintln!("cannot save the state: {error}");
    }
    *saved = Some(now);
    saved
}
fn load_state(new: bool, receiver: &mut Receiver) {
    let read = |name| state_file(name).filter(|_| !new).and_then(|path| std::fs::read(path).ok());
    if let Some(image) = read("nvs.bin") {
        fake::nvs::load_image(&image).expect("nvs.bin is damaged");
        let code = read("board.txt").and_then(|text| String::from_utf8(text).ok()?.trim().parse().ok());
        receiver.secret = code.unwrap_or(-1);
    } else if !new {
        receiver.secret = FIRST_CODE;
        firmware::prepare(receiver.mac, receiver.channel, FIRST_CODE as u32, receiver.vehicle)
            .expect("cannot save settings");
    }
    receiver.remote = (receiver.secret >= 0).then_some(hardware::REMOTE_MAC);
}
/// The hardware layer ends a run with a panic, whichever thread it happens on.
fn end_with_the_firmware() {
    let show = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let code = if info.payload().is::<Restarted>() {
            RESTART
        } else if info.payload().is::<DeepSleep>() {
            ASLEEP
        } else {
            show(info);
            1
        };
        let _saved = save_state();
        exit(code);
    }));
}
fn print(bytes: &[u8]) {
    let mut out = std::io::stdout();
    let _ = out.write_all(bytes).and_then(|()| out.flush());
}
fn read_commands(source: impl BufRead, commands: mpsc::Sender<Command>) {
    for line in source.lines().map_while(Result::ok) {
        match Command::parse(&line) {
            Ok(Some(command)) => drop(commands.send(command)),
            Ok(None) => {}
            Err(error) => eprintln!("{error}"),
        }
    }
}
fn save_picture(path: &str) {
    let (_, picture) = hardware::picture();
    let result = pm_simulator::write_png(path.as_ref(), &picture);
    if let Err(error) = result {
        eprintln!("cannot write {path}: {error}");
    }
}
/// 60 pictures a second are enough for a window.
const PICTURE_MS: i64 = 16;
/// How often it looks for changed settings and games.
const FILES_MS: i64 = 500;

fn main() {
    let mut args = std::env::args().skip(1);
    let (mut script, mut connection, mut woken, mut new, mut console) = (None, None, None, false, false);
    let mut games = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../fs/games"));
    let mut pet: Option<PathBuf> = None;
    while let Some(arg) = args.next() {
        let mut value = || args.next().unwrap_or_else(|| panic!("{arg} needs a value"));
        match arg.as_str() {
            "--state" => *STATE.lock().unwrap() = Some(value().into()),
            "--script" => script = Some(value()),
            "--connect" => connection = Some(TcpStream::connect(value()).expect("no connection to the window")),
            "--new" => new = true,
            "--woken" => woken = Some(value()),
            "--console" => console = true,
            "--games" => games = value().into(),
            "--pet" => pet = Some(value().into()),
            _ => panic!("unknown argument {arg}"),
        }
    }
    fake::reset();
    let mut simulation = Simulation::default();
    load_state(new, &mut simulation.receiver); // Before the clock runs, so that no executor is needed.
    let mut games = Games::install(games).expect("cannot install the games");
    if let Some(pet) = pet {
        firmware::install_pet(&pet).expect("cannot install the pet");
    }
    fake::time::use_real_clock();
    if let Some(by) = woken {
        hardware::wake(&by, &mut simulation, now_ms());
    }
    end_with_the_firmware();
    pm_hal::log::set_output(print);
    if console {
        fake::console::set_connected(true);
        std::thread::spawn(|| {
            let mut buffer = [0; 256];
            while let Ok(count @ 1..) = std::io::stdin().read(&mut buffer) {
                fake::console::send_bytes(&buffer[..count]);
            }
        });
    }

    hardware::attach(&simulation.world);
    access_point::start();
    let (sender, connected) = mpsc::channel();
    if let Some(stream) = &connection {
        let stream = stream.try_clone().unwrap();
        let _ = stream.set_nodelay(true);
        std::thread::spawn(move || {
            read_commands(BufReader::new(stream), sender);
            // The window was closed.
            let _saved = save_state();
            exit(0);
        });
    }
    let (sender, scripted) = mpsc::channel();
    if let Some(path) = script {
        let file = std::fs::File::open(&path).unwrap_or_else(|e| panic!("cannot open {path}: {e}"));
        read_commands(BufReader::new(file), sender);
    }
    simulation.advance(now_ms());
    hardware::drive_pins(&simulation);
    firmware::start();

    let (mut drawn, mut on, mut next_picture, mut next_files, mut script_at) = (0, false, 0, now_ms() + FILES_MS, 0);
    loop {
        let started = Instant::now();
        let now = now_ms();
        while script_at <= now
            && let Ok(command) = scripted.try_recv()
        {
            run(&command, &mut simulation, now, &mut script_at);
        }
        while let Ok(command) = connected.try_recv() {
            run(&command, &mut simulation, now, &mut 0);
        }
        simulation.advance(now);
        hardware::drive_pins(&simulation);
        hardware::exchange_packets(&mut simulation, now);
        let paired = simulation.receiver.remote.is_some() && simulation.receiver.pairing == Pairing::Idle;
        CODE.store(if paired { simulation.receiver.secret } else { -1 }, SeqCst);
        // Not only at the end: whoever starts the simulator may just kill it.
        if now >= next_files {
            next_files = now + FILES_MS;
            drop(save_state());
            games.update();
        }
        let text = fake::console::take_output();
        if console && !text.is_empty() {
            print(&text);
        }
        if let Some(stream) = &mut connection
            && now >= next_picture
        {
            next_picture = now + PICTURE_MS;
            let (draws, picture) = hardware::picture();
            if (draws, picture.on) != (drawn, on) {
                (drawn, on) = (draws, picture.on);
                let _ = picture.write(stream).and_then(|()| stream.flush());
            }
        }
        std::thread::sleep(Duration::from_millis(1).saturating_sub(started.elapsed()));
    }
}
fn run(command: &Command, simulation: &mut Simulation, now: i64, wait_until: &mut i64) {
    match command {
        Command::Quit => {
            let _saved = save_state();
            exit(0);
        }
        Command::Console(line) => fake::console::send(&format!("{line}\n")),
        Command::Status => {
            let board = &simulation.receiver;
            let input = board.input.unwrap_or_default();
            let vibrations = simulation.world.lock().unwrap().vibrations;
            println!(
                "status: paired {} connected {} packets {} x {:.2} y {:.2} button {} vibrations {vibrations}",
                board.remote.is_some(),
                board.connected(now),
                board.inputs,
                input.x,
                input.y,
                input.c
            );
        }
        Command::Screenshot(path) => save_picture(path),
        Command::Wait(ms) => *wait_until = now + *ms as i64,
        Command::Screen(name) => {
            if !firmware::show_screen(name) {
                eprintln!("no screen \"{name}\"");
            }
        }
        _ => simulation.apply(command, now),
    }
}
