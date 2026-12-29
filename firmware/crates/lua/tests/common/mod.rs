//! A small deterministic `game` API for tests, like `GameHost` in
//! `scripts/play_game.py`. The firmware's real API is in `pm_app`.
#![allow(dead_code)]
use pm_lua::{Arg, Args, Config, Failure, Function, Type, Vm};
use std::{
    cell::{Cell, RefCell},
    ffi::{CStr, CString},
    path::PathBuf,
};

thread_local! {
    pub static DRAWN: Cell<usize> = const { Cell::new(0) };
    pub static SPRITES: RefCell<Vec<(i32, bool)>> = const { RefCell::new(Vec::new()) };
    pub static SAVED: RefCell<Vec<i32>> = const { RefCell::new(Vec::new()) };
    static RNG: Cell<u32> = const { Cell::new(42) };
}
fn draw(_: &mut Args) -> Result<usize, Failure> {
    DRAWN.set(DRAWN.get() + 1);
    Ok(0)
}
fn sprite(args: &mut Args) -> Result<usize, Failure> {
    let tint_ok = args.top() == 5 || args.kind(6) == Type::Number;
    SPRITES.with_borrow_mut(|s| s.push((args.top(), tint_ok)));
    draw(args)
}
fn nothing(_: &mut Args) -> Result<usize, Failure> {
    Ok(0)
}
fn save_score(args: &mut Args) -> Result<usize, Failure> {
    let value = args.integer(1)?;
    SAVED.with_borrow_mut(|s| s.push(value));
    Ok(0)
}
fn random(args: &mut Args) -> Result<usize, Failure> {
    let limit = args.integer(1)? as u32;
    RNG.set(RNG.get().wrapping_mul(1_664_525).wrapping_add(1_013_904_223));
    args.push_integer((RNG.get() % limit) as i32);
    Ok(1)
}
fn screen(args: &mut Args) -> Result<usize, Failure> {
    args.push_number(466.0);
    args.push_number(466.0);
    args.push_boolean(false);
    args.push_boolean(true);
    args.push_boolean(true);
    Ok(5)
}
pub const API: &[(&CStr, Function)] = &[
    (c"rect", draw),
    (c"text", draw),
    (c"tone", nothing),
    (c"haptic", nothing),
    (c"save_score", save_score),
    (c"repeat_input", nothing),
    (c"random", random),
    (c"sequence", nothing),
    (c"screen", screen),
    (c"texture", nothing),
    (c"sprite", sprite),
    (c"column", draw),
    (c"exit", draw),
];

pub unsafe fn system_memory(block: *mut u8, old: usize, new: usize) -> *mut u8 {
    // SAFETY: the VM passes its own blocks with their right size.
    unsafe { pm_hal::heap::resize(block, old, new, pm_hal::Pool::Psram) }
}
pub fn config(functions: &'static [(&'static CStr, Function)]) -> Config {
    Config { budget: 256 * 1024, realloc: system_memory, now_us: || 0, random: || 0x1234_5678, stack_end: 0, functions }
}
pub const SECOND: i64 = 1_000_000;

pub struct Game(pub Vm);
impl Game {
    /// Runs a game from `fs/games`, with more Lua code behind it.
    pub fn new(name: &str, extra: &str) -> Game {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../../fs/games/{name}.lua"));
        Self::from_source(&(std::fs::read_to_string(path).unwrap() + "\n" + extra), 123).unwrap()
    }
    pub fn from_source(source: &str, best: i32) -> Result<Game, String> {
        DRAWN.set(0);
        RNG.set(42);
        SPRITES.take();
        SAVED.take();
        let mut vm = Vm::new(config(API)).unwrap();
        let text = |e: Vec<u8>| String::from_utf8(e).unwrap();
        vm.bootstrap(SECOND).map_err(text)?;
        vm.load(source.as_bytes(), c"game").map_err(text)?;
        vm.run(SECOND).map_err(text)?;
        let mut game = Game(vm);
        game.try_call("init", &[Arg::Integer(best)])?;
        game.0.collect();
        Ok(game)
    }
    pub fn try_call(&mut self, name: &str, args: &[Arg]) -> Result<bool, String> {
        let text = |e: Vec<u8>| String::from_utf8(e).unwrap();
        assert!(self.0.find(&CString::new(name).unwrap()).map_err(text)?, "{name} is not a function");
        self.0.call(args, true, SECOND).map_err(text)
    }
    /// False if the callback returned `false`.
    pub fn call(&mut self, name: &str, args: &[Arg]) -> bool {
        self.try_call(name, args).unwrap_or_else(|e| panic!("{name}: {e}"))
    }
    pub fn event(&mut self, kind: i32) -> bool {
        self.event_at(kind, 0.0, 0.0)
    }
    pub fn event_at(&mut self, kind: i32, x: f32, y: f32) -> bool {
        self.call("event", &[Arg::Integer(kind), Arg::Number(x), Arg::Number(y)])
    }
    pub fn update(&mut self, dt: f32, y: f32, joystick: bool) -> bool {
        self.call("update", &[Arg::Number(dt), Arg::Number(0.0), Arg::Number(y), Arg::Boolean(joystick)])
    }
    /// Number of drawing commands of one frame.
    pub fn draw(&mut self) -> usize {
        DRAWN.set(0);
        self.call("draw", &[]);
        DRAWN.get()
    }
}
