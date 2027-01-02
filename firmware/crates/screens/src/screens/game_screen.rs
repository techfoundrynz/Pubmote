//! Runs one installed Lua game.
//! The functions a game can call are in `game_api.rs`.
use crate::screens::{
    game_api::{API, Host, host, show_frame},
    ui_access::{global, open_screen, screen_from_raw, set_screen},
};
use crate::{display::event_loop::invoke_from_event_loop, ui::ui_local::ui_local, ui_operation::*};
use alloc::{boxed::Box, ffi::CString, format, string::String, vec::Vec};
use core::{cell::RefCell, ffi::CStr, fmt::Write};
use pm_control::{input_router::*, remoteinputs::remote_data};
use pm_hal::{EspErr, Pool, exec, heap, loge, sync::Mutex, system, task, time};
use pm_lua::{Arg, Config, Vm};
use pm_services::{buzzer::buzzer_stop, game_store::*, sleep_timer::reset_sleep_timer};
use pm_settings::store::{nvs_read_int, nvs_write_int};
use pm_ui::{
    Screen,
    slint::{ModelRc, SharedString},
};
use sha2::{Digest, Sha256};

const TAG: &CStr = c"PUBMOTE-GAME_SCREEN";
const LUA_BUDGET: usize = 512 * 1024;
const FRAME_TIME_US: i64 = 20_000;
/// A canvas draws the whole picture in a callback.
const CANVAS_TIME_US: i64 = 100_000;
/// Initialization decodes bounded package textures; frame callbacks retain 20 ms.
const INIT_TIME_US: i64 = 1_000_000;

#[derive(Default)]
struct Session {
    vm: Option<Vm>,
    /// The game on the screen; empty when none is.
    active: String,
    selected: Option<usize>,
    score_key: String,
    kept_key: String,
    /// The stored value of `game.keep`.
    kept: u32,
    /// The score is saved, so the next request may leave the screen.
    exit_saved: bool,
    last_tick: i64,
}
ui_local! { static SESSION: RefCell<Session> = RefCell::default(); }
fn session<R>(f: impl FnOnce(&mut Session) -> R) -> R {
    SESSION.with(|session| f(&mut session.borrow_mut()))
}
/// Filled by a worker while the UI shows "Loading games...".
static CATALOG: Mutex<Vec<GameInfo>> = Mutex::new(Vec::new());
/// Script, stored score and kept number, from the loading worker to the UI task.
static PACKAGE: Mutex<Option<(Vec<u8>, u32, u32)>> = Mutex::new(None);

unsafe fn lua_memory(block: *mut u8, old: usize, new: usize) -> *mut u8 {
    // SAFETY: Lua passes back its blocks with their right size.
    unsafe { heap::resize(block, old, new, Pool::Psram) }
}

fn stop_vm(error: Option<&str>) {
    if let Some(error) = error {
        loge!(TAG, "{error}");
        global(|state| state.set_game_error(error.into()));
    }
    drop(session(|s| s.vm.take()));
    buzzer_stop();
    set_drawing(false);
}

/// Runs `call` with the VM. Stops the game and returns `None` if it fails, or if
/// no game runs. The VM is outside of its cell meanwhile, because the game's
/// functions use other parts of the UI state.
fn protected<R>(callback: &str, call: impl FnOnce(&mut Vm) -> Result<R, Vec<u8>>) -> Option<R> {
    let mut vm = session(|s| s.vm.take())?;
    let result = call(&mut vm);
    session(|s| s.vm = Some(vm));
    match result {
        Ok(value) => Some(value),
        Err(mut message) => {
            message.truncate(110);
            stop_vm(Some(&format!("Game stopped ({callback}): {}", String::from_utf8_lossy(&message))));
            None
        }
    }
}

/// Calls a global function of the game, which must exist. Returns true if the
/// game asks for a redraw: it returned anything but `false`.
fn callback(name: &CStr, args: &[Arg], answer: bool, time_us: i64) -> Option<bool> {
    let label = name.to_str().unwrap_or_default();
    if !protected(label, |vm| vm.find(name))? {
        stop_vm(Some("Game is missing a required callback"));
        return None;
    }
    protected(label, |vm| vm.call(args, answer, time_us))
}

fn frame_time() -> i64 {
    if host(|host| host.canvas.is_some()) { CANVAS_TIME_US } else { FRAME_TIME_US }
}

fn set_drawing(drawing: bool) {
    host(|host| host.drawing = drawing);
}

fn render() {
    host(|host| host.frame.clear());
    set_drawing(true);
    let drawn = callback(c"draw", &[], false, frame_time());
    set_drawing(false);
    if drawn.is_some() {
        host(|host| show_frame(host));
    }
}

fn key(kind: i32) {
    invoke_from_event_loop(move || {
        if global(|state| state.get_screen()) == Some(Screen::Game) {
            handle_game_event(kind, 0.0, 0.0);
        }
    });
}

pub fn game_refresh_catalog() {
    ui_operation_start(
        "Loading games...",
        Box::pin(exec::on_worker(|| {
            let games = game_store_list(GAME_MAX_INSTALLED);
            *CATALOG.lock() = games;
            Ok(())
        })),
        Some(Box::new(|| {
            let titles: Vec<SharedString> = {
                let mut catalog = CATALOG.lock();
                catalog.sort_by(|a, b| a.title.as_bytes().cmp(b.title.as_bytes()));
                catalog.iter().map(|game| game.title.as_str().into()).collect()
            };
            global(|state| state.set_installed_games(titles.as_slice().into()));
        })),
    );
}

pub fn handle_game_launch(index: i32) {
    let Ok(index) = usize::try_from(index) else { return };
    if index >= CATALOG.lock().len() {
        return;
    }
    session(|s| s.selected = Some(index));
    set_screen(Screen::Game);
}

/// The NVS key of a game's best score.
pub fn game_score_key(id: &str) -> String {
    game_key(id, "hi", "g")
}
/// The NVS key of the number of `game.keep`.
pub fn game_kept_key(id: &str) -> String {
    game_key(id, "kp", "k")
}
fn game_key(id: &str, suffix: &str, prefix: &str) -> String {
    if id.len() <= 11 {
        return format!("{id}_{suffix}");
    }
    // NVS keys are limited to 15 bytes; don't alias IDs sharing a prefix.
    let mut key = String::from(prefix);
    for byte in &Sha256::digest(id.as_bytes())[..7] {
        let _ = write!(key, "{byte:02x}");
    }
    key
}

pub fn setup_game_properties() {
    let Some(index) = session(|s| s.selected) else { return };
    let Some(id) = CATALOG.lock().get(index).map(|game| game.id.clone()) else { return };
    let (key, kept_key) = (game_score_key(&id), game_kept_key(&id));
    session(|s| {
        s.exit_saved = false;
        s.active = id.clone();
        s.score_key = key.clone();
        s.kept_key = kept_key.clone();
    });
    let next = Host::default();
    global(|state| {
        state.set_game_error("".into());
        state.set_game_draw(ModelRc::from(next.model.clone()));
        state.set_game_positions(ModelRc::from(next.positions.clone()));
    });
    drop(host(|host| core::mem::replace(host, next)));

    ui_operation_start(
        "Loading game...",
        Box::pin(exec::on_worker(move || {
            let score = nvs_read_int(&key).unwrap_or(0);
            let kept = nvs_read_int(&kept_key).unwrap_or(0);
            let source = game_store_read(&id).ok_or(EspErr::INVALID_STATE)?;
            if game_store_metadata(&source).is_none_or(|info| info.id != id) {
                return Err(EspErr::INVALID_STATE);
            }
            *PACKAGE.lock() = Some((source, score, kept));
            Ok(())
        })),
        Some(Box::new(|| {
            let package = PACKAGE.lock().take();
            if let Some((source, score, kept)) = package {
                host(|host| (host.best_score, host.kept) = (score, kept));
                session(|s| s.kept = kept);
                start_game(source, score, kept);
            }
        })),
    );
}

fn start_game(source: Vec<u8>, score: u32, kept: u32) {
    let vm = Vm::new(Config {
        budget: LUA_BUDGET,
        realloc: lua_memory,
        // The simulator only counts steps: a busy computer can pause it for longer than a frame.
        now_us: if cfg!(target_os = "none") { time::now_us } else { || 0 },
        random: system::random,
        stack_end: task::stack_end(),
        functions: API,
    });
    let Some(vm) = vm else {
        stop_vm(Some("Not enough PSRAM to start game"));
        return;
    };
    let name = session(|s| {
        s.vm = Some(vm);
        CString::new(s.active.as_str()).unwrap_or_default()
    });
    if protected("startup", |vm| vm.bootstrap(FRAME_TIME_US)).is_none() {
        return;
    }
    let loaded = protected("load", |vm| vm.load(&source, &name));
    drop(source);
    if loaded.is_none() {
        return;
    }
    if protected("startup", |vm| vm.run(INIT_TIME_US)).is_none()
        || callback(c"init", &[Arg::Integer(score as i32), Arg::Integer(kept as i32)], false, INIT_TIME_US).is_none()
    {
        return;
    }
    // Discard source/initialization temporaries before the frame budget applies.
    // Whack releases its compressed texture constants after decoding them.
    session(|s| s.vm.as_mut().map(Vm::collect));
    let repeat = host(|host| host.repeat);
    input_router_claim(InputAction::StickUp, Some(|| key(1)), INPUT_ONCE);
    input_router_claim(InputAction::StickDown, Some(|| key(2)), repeat);
    input_router_claim(InputAction::StickLeft, Some(|| key(3)), repeat);
    input_router_claim(InputAction::StickRight, Some(|| key(4)), repeat);
    // Release the default double-click Back so Return goes out on the press edge.
    // While double-press is claimed, every press waits for release plus the click
    // window, and rapid gameplay presses turn into an exit. Click-then-hold exits.
    input_router_claim(InputAction::DoublePress, None, INPUT_ONCE);
    input_router_claim(InputAction::DoubleHold, Some(handle_game_back), INPUT_ONCE);
    input_router_claim(InputAction::Menu, Some(handle_game_back), INPUT_ONCE);
    session(|s| s.last_tick = time::now_us());
    render();
}

fn running() -> bool {
    session(|s| s.vm.is_some())
}

/// The frame timer of the game screen.
pub fn handle_game_tick() {
    if ui_processing_active() || !running() {
        return;
    }
    let now = time::now_us();
    let last = session(|s| core::mem::replace(&mut s.last_tick, now));
    let ms = (now - last) / 1000;
    let dt = (if (0..=250).contains(&ms) { ms } else { 33 }) as f64 / 1000.0;
    let stick = remote_data();
    let joystick = global(|state| state.get_joystick_supported()).unwrap_or(false);
    let args = [Arg::Number(dt as f32), Arg::Number(stick.js_x), Arg::Number(stick.js_y), Arg::Boolean(joystick)];
    if callback(c"update", &args, true, frame_time()) == Some(true) {
        render();
    }
}

/// Touch, button and stick events; see `docs/installable-games.md` for `kind`.
pub fn handle_game_event(kind: i32, x: f32, y: f32) {
    reset_sleep_timer();
    if ui_processing_active() || !running() {
        return;
    }
    if callback(c"event", &[Arg::Integer(kind), Arg::Number(x), Arg::Number(y)], true, frame_time()) == Some(true) {
        render();
    }
}

pub fn teardown_game_properties() {
    stop_vm(None);
    session(|s| s.active.clear());
    host(|host| host.canvas = None);
    // Keep displayed rows through Slint's exit animation; VM memory is freed now.
}

pub fn handle_game_back() {
    open_screen(Screen::Games);
}

/// Saves a new best score and the kept number before the screen changes. True if the exit has to
/// wait for that; it then repeats the request for `destination`.
pub fn game_screen_prepare_exit(destination: i32) -> bool {
    let (score, kept) = host(|host| (host.best_score, host.kept));
    let keys = session(|s| {
        (!s.exit_saved && !s.active.is_empty() && (score != 0 || kept != s.kept))
            .then(|| (s.score_key.clone(), s.kept_key.clone()))
    });
    let Some((key, kept_key)) = keys else { return false };
    ui_operation_start(
        "Saving game score...",
        Box::pin(exec::on_worker(move || {
            if kept != nvs_read_int(&kept_key).unwrap_or(0) {
                nvs_write_int(&kept_key, kept)?;
            }
            let stored = nvs_read_int(&key).unwrap_or(0);
            if score > stored { nvs_write_int(&key, score) } else { Ok(()) }
        })),
        Some(Box::new(move || {
            session(|s| s.exit_saved = true);
            if let Some(screen) = screen_from_raw(destination) {
                set_screen(screen);
            }
        })),
    );
    true
}
