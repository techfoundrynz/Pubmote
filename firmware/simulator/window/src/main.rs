//! Shows the simulated remote and its controls: `pm-simulator-window <remote program> [arguments for it]`.
//!
//! It starts the remote as a second process, sends it commands and shows the pictures that come back.
//! When the remote restarts or wakes from deep sleep, its process is started again, with the same state.
use pm_simulator_link::{ASLEEP, Picture, RESTART};
use slint::{Image, Rgba8Pixel, SharedPixelBuffer, Timer, TimerMode, Weak};
use std::{
    io::{BufReader, Write},
    net::{TcpListener, TcpStream},
    process::{Command, ExitCode},
    sync::{Arc, Condvar, Mutex},
    time::Duration,
};

slint::include_modules!();

/// The connection to the remote that runs now.
#[derive(Default)]
struct Remote {
    stream: Option<TcpStream>,
    /// Commands that describe the surroundings. A remote that starts again needs them all.
    controls: Vec<(&'static str, String)>,
    /// What the person did to wake the remote: "button" or "charger".
    wake: Option<&'static str>,
}
type SharedRemote = Arc<(Mutex<Remote>, Condvar)>;

fn send(remote: &SharedRemote, line: &str) {
    let mut state = remote.0.lock().unwrap();
    match &mut state.stream {
        // The process may have ended just now; the thread below notices.
        Some(stream) => drop(writeln!(stream, "{line}")),
        None => {
            let charger = (line == "charging on").then_some("charger");
            let button = line.contains("click") || line == "button down";
            state.wake = button.then_some("button").or(charger).or(state.wake);
            remote.1.notify_all();
        }
    }
}
/// Outside of a round panel the window shows its background.
fn image(picture: &Picture, round: bool) -> Image {
    let (width, height) = (picture.width as i32, picture.height as i32);
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(width as u32, height as u32);
    for (i, (out, rgb)) in buffer.make_mut_slice().iter_mut().zip(picture.rgb().chunks(3)).enumerate() {
        let (x, y) = (2 * (i as i32 % width) + 1 - width, 2 * (i as i32 / width) + 1 - height);
        if !round || x * x + y * y <= width * height {
            *out = Rgba8Pixel::new(rgb[0], rgb[1], rgb[2], 255);
        }
    }
    Image::from_rgba8(buffer)
}
/// Shows the pictures of one remote until its process ends.
fn show(remote: &SharedRemote, stream: TcpStream, window: &Weak<RemoteWindow>, round: bool) {
    let mut input = BufReader::with_capacity(1 << 20, stream);
    // The window shows only the newest picture, if it is slower than the remote.
    let newest = Arc::new(Mutex::new(None));
    while let Ok(picture) = Picture::read(&mut input) {
        let shown = newest.lock().unwrap().replace(picture).is_none();
        let newest = newest.clone();
        if shown {
            let show = move |window: RemoteWindow| {
                let picture = newest.lock().unwrap().take();
                window.set_panel(picture.map(|p| image(&p, round)).unwrap_or_default());
            };
            let _ = window.upgrade_in_event_loop(show);
        }
    }
    remote.0.lock().unwrap().stream = None;
}
fn run(mut program: Vec<String>, remote: SharedRemote, window: Weak<RemoteWindow>, round: bool) {
    let status = |text: &'static str| {
        let _ = window.upgrade_in_event_loop(move |w| w.set_status(text.into()));
    };
    let listener = TcpListener::bind("127.0.0.1:0").expect("no local connection");
    let address = listener.local_addr().unwrap().to_string();
    let mut woken: Option<&str> = None;
    loop {
        let mut command = Command::new(&program[0]);
        command.args(&program[1..]).args(["--connect", &address]).args(woken.iter().flat_map(|by| ["--woken", *by]));
        let mut child = command.spawn().expect("cannot start the remote");
        // The remote connects first of all. If it cannot even do that, its own message says why.
        listener.set_nonblocking(true).unwrap();
        let stream = loop {
            match listener.accept() {
                Ok((stream, _)) => break Some(stream),
                Err(_) if child.try_wait().is_ok_and(|status| status.is_some()) => break None,
                Err(_) => std::thread::sleep(Duration::from_millis(10)),
            }
        };
        if let Some(mut stream) = stream {
            stream.set_nonblocking(false).unwrap();
            let mut state = remote.0.lock().unwrap();
            for (name, value) in &state.controls {
                let _ = writeln!(stream, "{name} {value}");
            }
            state.stream = stream.try_clone().ok();
            drop(state);
            status("");
            show(&remote, stream, &window, round);
        }
        // From now on there is a saved state.
        program.retain(|argument| argument != "--new");
        match child.wait().ok().and_then(|status| status.code()) {
            Some(RESTART) => woken = None,
            Some(ASLEEP) => {
                status("Asleep. Press Enter to wake it.");
                let mut state = remote.0.lock().unwrap();
                state.wake = None;
                woken = remote.1.wait_while(state, |s| s.wake.is_none()).unwrap().wake;
            }
            code => {
                eprintln!("The remote ended: {code:?}");
                return status("The remote ended. See the log.");
            }
        }
    }
}
/// The controls window has no callbacks for its values, so they are compared 20 times a second.
fn send_changes(controls: &SimulatorControls, remote: &SharedRemote) {
    let on = |value: bool| if value { "on" } else { "off" }.to_string();
    let mut now = vec![
        ("battery", controls.get_battery().round().to_string()),
        ("remote-battery", controls.get_remote_battery().round().to_string()),
        ("charge-current", controls.get_charge_current().round().to_string()),
        ("rssi", controls.get_rssi().round().to_string()),
        ("joystick-x", controls.get_joystick_x().to_string()),
        ("joystick-y", controls.get_joystick_y().to_string()),
        ("connected", on(controls.get_connected())),
        ("charging", on(controls.get_charging())),
        ("left-pad", on(controls.get_left_pad())),
        ("right-pad", on(controls.get_right_pad())),
        ("speed", controls.get_speed().to_string()),
    ];
    // A speed command ends the animation.
    now.push(("animate", on(controls.get_animate())));
    let old = std::mem::replace(&mut remote.0.lock().unwrap().controls, now.clone());
    if old.is_empty() {
        return;
    }
    let speed_changed = old[10] != now[10];
    for (old, new) in old.iter().zip(&now) {
        if old != new || new.0 == "animate" && speed_changed {
            send(remote, &format!("{} {}", new.0, new.1));
        }
    }
}
fn main() -> ExitCode {
    let mut program: Vec<String> = std::env::args().skip(1).collect();
    let mut option =
        |name: &str| program.iter().position(|a| a == name).map(|at| program.drain(at..at + 2).nth(1).unwrap());
    let size =
        option("--size").and_then(|s| s.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))));
    let Some((width, height)): Option<(f32, f32)> = size.filter(|_| !program.is_empty()) else {
        eprintln!("usage: pm-simulator-window --size <width>x<height> <remote program> [arguments]");
        return ExitCode::FAILURE;
    };
    let window = RemoteWindow::new().unwrap();
    let controls = SimulatorControls::new().unwrap();
    window.set_panel_width(width);
    window.set_panel_height(height);

    let remote = SharedRemote::default();
    send_changes(&controls, &remote);
    let to = |remote: &SharedRemote| {
        let remote = remote.clone();
        move |line: &str| send(&remote, line)
    };
    let tell = to(&remote);
    window.on_touch(move |x, y| tell(&format!("touch {} {}", (x * width) as i32, (y * height) as i32)));
    let tell = to(&remote);
    window.on_release(move || tell("release"));
    let tell = to(&remote);
    window.on_input(move |key| {
        tell(match key {
            0 => "stick 0 1",
            1 => "stick 0 -1",
            2 => "button down", // Held as long as the key: a long press switches the remote off.
            3 => "double-click",
            4 => "stick -1 0",
            5 => "stick 1 0",
            7 => "button up",
            8 => "flick 0 -1",
            9 => "flick 0 1",
            10 => "button2 down",
            11 => "button2 up",
            12 => "button3 down",
            13 => "button3 up",
            _ => "stick 0 0",
        })
    });
    let tell = to(&remote);
    // A button of the controls window moves the stick for a moment.
    controls.on_input(move |key| {
        tell(match key {
            0 => "flick 0 1",
            1 => "flick 0 -1",
            2 => "click",
            3 => "double-click",
            4 => "flick -1 0",
            _ => "flick 1 0",
        })
    });
    let tell = to(&remote);
    controls.on_navigate(move |screen| tell(&format!("screen {screen}")));
    let tell = to(&remote);
    controls.on_board_lights(move |lights| tell(&format!("board-lights {lights}")));

    let timer = Timer::default();
    let (weak, shared) = (controls.as_weak(), remote.clone());
    timer.start(TimerMode::Repeated, Duration::from_millis(50), move || {
        send_changes(&weak.unwrap(), &shared);
    });
    let weak = window.as_weak();
    std::thread::spawn(move || run(program, remote, weak, width == height));
    // Closing one window closes both.
    let quit = || {
        let _ = slint::quit_event_loop();
        slint::CloseRequestResponse::HideWindow
    };
    controls.window().on_close_requested(quit);
    window.window().on_close_requested(quit);
    controls.show().unwrap();
    window.run().unwrap();
    // Ends the remote too: its connection closes.
    ExitCode::SUCCESS
}
