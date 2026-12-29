//! Device checks of the Lua crate: number formats, error jumps and the games.
#![no_std]
extern crate alloc;
use alloc::{format, string::String, vec::Vec};
use core::{
    alloc::{GlobalAlloc, Layout},
    ffi::{CStr, c_char},
};
use pm_core::cformat::{Value, snprintf};
use pm_lua::{Arg, Args, Config, Failure, Function, Vm, libc};

unsafe extern "C" {
    fn malloc(size: usize) -> *mut u8;
    fn free(block: *mut u8);
    fn say(text: *const c_char);
    fn fail() -> !;
}
macro_rules! say {
    ($($a:tt)*) => {{
        let text = format!($($a)*) + "\0";
        // SAFETY: ends with a NUL.
        #[allow(unused_unsafe)]
        unsafe { say(text.as_ptr().cast()) }
    }};
}
#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    say!("PANIC {info}");
    // SAFETY: ends the program.
    unsafe { fail() }
}
struct Heap;
#[global_allocator]
static HEAP: Heap = Heap;
// SAFETY: newlib's malloc aligns to 8 bytes, which is all this program needs.
unsafe impl GlobalAlloc for Heap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        assert!(layout.align() <= 8);
        // SAFETY: always allowed.
        unsafe { malloc(layout.size()) }
    }
    unsafe fn dealloc(&self, block: *mut u8, _: Layout) {
        // SAFETY: comes from `alloc`.
        unsafe { free(block) }
    }
}

/// Counts of checked lines, failed lines and math results that differ at all.
static mut COUNTS: [u32; 3] = [0; 3];

fn matches(line: &str) -> bool {
    let hex = |s: &str| u32::from_str_radix(s, 16).unwrap();
    let parts: Vec<&str> = line.split('|').collect();
    let print = |value| {
        let (format, rest) =
            if parts.len() > 5 { (format!("{}|", parts[2]), &parts[4..]) } else { (parts[2].into(), &parts[3..]) };
        let mut out = [0; 400];
        let len = snprintf(&mut out, format.as_bytes(), value);
        rest[0].parse() == Ok(len) && rest[1..].join("|").as_bytes() == &out[..len]
    };
    match parts[0] {
        "F" => print(Value::Float(f64::from_bits(u64::from_str_radix(parts[1], 16).unwrap()))),
        "I" => print(Value::Int(parts[1].parse().unwrap())),
        "S" => {
            let (value, used) = libc::parse_float(parts[1].as_bytes());
            value.to_bits() == hex(parts[2]) && parts[3].parse() == Ok(used)
        }
        "M" => {
            let y = u32::from_str_radix(parts[3], 16).map_or(0.0, f32::from_bits);
            let got = libc::math(parts[1], f32::from_bits(hex(parts[2])), y).unwrap();
            let expected = f32::from_bits(hex(parts[4]));
            if got.to_bits() == expected.to_bits() || got.is_nan() && expected.is_nan() {
                return true;
            }
            // SAFETY: one thread.
            unsafe { COUNTS[2] += 1 };
            got.to_bits().abs_diff(expected.to_bits()) <= 2
        }
        _ => false,
    }
}
/// Checks one line of `golden/picolibc.txt`.
///
/// # Safety
/// `line` is a C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn check_line(line: *const c_char) {
    // SAFETY: promised by the caller; one thread.
    unsafe {
        let whole = line;
        let line = CStr::from_ptr(line).to_str().unwrap();
        COUNTS[0] += 1;
        if !matches(line) {
            COUNTS[1] += 1;
            say(CStr::as_ptr(CStr::from_ptr(whole)));
        }
    }
}

unsafe fn memory(block: *mut u8, old: usize, new: usize) -> *mut u8 {
    // SAFETY: Lua passes its own blocks with their right size.
    unsafe {
        let next = if new > 0 { malloc(new) } else { core::ptr::null_mut() };
        if !block.is_null() && (new == 0 || !next.is_null()) {
            next.copy_from_nonoverlapping(block, old.min(new));
            free(block);
        }
        next
    }
}
fn nothing(_: &mut Args) -> Result<usize, Failure> {
    Ok(0)
}
fn random(args: &mut Args) -> Result<usize, Failure> {
    static mut SEED: u32 = 42;
    let limit = args.integer(1)? as u32;
    // SAFETY: one thread.
    let next = unsafe {
        SEED = SEED.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        SEED % limit
    };
    args.push_integer(next as i32);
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
fn refuse(_: &mut Args) -> Result<usize, Failure> {
    Err(Failure::Argument(2, c"out of range"))
}
const API: &[(&CStr, Function)] = &[
    (c"rect", nothing),
    (c"text", nothing),
    (c"tone", nothing),
    (c"haptic", nothing),
    (c"save_score", nothing),
    (c"repeat_input", nothing),
    (c"random", random),
    (c"sequence", nothing),
    (c"screen", screen),
    (c"texture", nothing),
    (c"sprite", nothing),
    (c"column", nothing),
    (c"exit", nothing),
    (c"refuse", refuse),
];
/// Less than in the firmware: this program has internal RAM only.
const BUDGET: usize = 110 * 1024;
fn config() -> Config {
    Config { budget: BUDGET, realloc: memory, now_us: || 0, random: || 7, stack_end: 0, functions: API }
}
fn new_vm() -> Vm {
    let mut vm = Vm::new(config()).unwrap();
    vm.bootstrap(1_000_000).unwrap();
    vm
}
fn text(error: Vec<u8>) -> String {
    String::from_utf8(error).unwrap()
}
fn run(vm: &mut Vm, source: &str) -> String {
    match vm.load(source.as_bytes(), c"g") {
        Ok(()) => vm.run(1_000_000).err().map(text).unwrap_or_default(),
        Err(error) => text(error),
    }
}

fn errors() {
    let mut vm = new_vm();
    for round in 0..200 {
        // From C, from Lua and from Rust, at different depths of the C stack.
        assert_eq!(run(&mut vm, "x = = 1"), "[string \"g\"]:1: unexpected symbol near '='");
        assert_eq!(run(&mut vm, "error('no')"), "[string \"g\"]:1: no");
        assert_eq!(run(&mut vm, "game.refuse(1, 2)"), "[string \"g\"]:1: bad argument #2 to 'refuse' (out of range)");
        let nested =
            "local t = {3,1,2} table.sort(t, function(a, b) string.gsub('ab', '%w', function() game.refuse() end) end)";
        assert!(run(&mut vm, nested).ends_with("(out of range)"));
        assert_eq!(run(&mut vm, "local s = string.format('%.2f %d', 1/3, 7) assert(s == '0.33 7')"), "");
        if round % 50 == 0 {
            assert!(run(&mut vm, "while true do end").ends_with("Game exceeded execution budget"));
            assert_eq!(run(&mut vm, "local t = {} for i = 1, 1e6 do t[i] = {i} end"), "not enough memory");
            // The Lua stack is in the budget, so this is not a "stack overflow".
            assert_eq!(run(&mut vm, "local function f() return 1 + f() end f()"), "not enough memory");
        }
        vm.collect();
    }
    say!("errors ok, {} bytes in use", vm.memory());
}

/// The stack of the user interface, without what it uses before it calls a game.
const STACK: usize = 27 * 1024;
/// Runs `f`, with the end of its stack as the argument. Returns the bytes that it used.
#[inline(never)]
fn stack_of(f: impl FnOnce(usize)) -> usize {
    let mark = 0u32;
    let top = &raw const mark as usize & !15;
    let bottom = top - 2 * STACK;
    // SAFETY: unused memory below the stack of the only thread. `f` is not deeper than 512 bytes yet.
    unsafe {
        for at in (bottom..top - 512).step_by(4) {
            (at as *mut u32).write_volatile(0xA5A5_A5A5);
        }
        f(top - STACK);
        let free = (bottom..top).step_by(4).take_while(|at| (*at as *const u32).read_volatile() == 0xA5A5_A5A5);
        2 * STACK - free.count() * 4
    }
}
fn deep_calls() {
    let nest = |open: &str, close: &str, n: usize| open.repeat(n) + "1" + &close.repeat(n);
    let blocks = |open: &str, n: usize| open.repeat(n) + &"end ".repeat(n);
    let find = |pattern: &str, n: usize| format!("string.find(string.rep('a', 300), string.rep('{pattern}', {n}))");
    let recursion = |call: &str| format!("local function r() {call} end r()");
    let scripts = [
        ("callbacks of gsub", recursion("string.gsub('a', 'a', r)"), "C stack overflow"),
        ("callbacks of sort", recursion("table.sort({2, 1, 3}, r)"), "C stack overflow"),
        ("150 brackets", format!("x = {}", nest("(", ")", 150)), "C stack overflow"),
        ("150 tables", format!("x = {}", nest("{", "}", 150)), "C stack overflow"),
        ("150 functions", blocks("x = function() ", 150), "C stack overflow"),
        ("150 blocks", blocks("if x then ", 150), "C stack overflow"),
        ("20 functions", blocks("x = function() ", 20), ""),
        ("40 blocks", blocks("if x then ", 40), ""),
        ("40 tables", format!("x = {}", nest("{", "}", 40)), ""),
        ("90 parts of a pattern", find("a?", 90), ""),
        ("150 parts of a pattern", find("a?", 150), "pattern too complex"),
    ];
    for (name, script, expected) in scripts {
        let mut result = String::new();
        let used = stack_of(|stack_end| {
            let mut vm = Vm::new(Config { stack_end, ..config() }).unwrap();
            vm.bootstrap(1_000_000).unwrap();
            result = run(&mut vm, &script);
            // The next script works.
            assert_eq!(run(&mut vm, "assert(string.gsub('ab', '%w', function() return 'c' end) == 'cc')"), "");
        });
        say!("{name}: {used} bytes of stack, {result}");
        assert!(used < STACK - 1024 && if expected.is_empty() { result.is_empty() } else { result.contains(expected) });
    }
}

/// Plays each game of `files`: name and source, as C strings, ended by an empty name.
///
/// # Safety
/// `files` has that form.
unsafe fn games(mut files: *const c_char) {
    loop {
        // SAFETY: promised by the caller.
        let [name, source] = [(); 2].map(|_| unsafe {
            let text = CStr::from_ptr(files);
            if !text.is_empty() {
                files = files.add(text.count_bytes() + 1);
            }
            text
        });
        if name.is_empty() {
            return;
        }
        let mut vm = new_vm();
        vm.load(source.to_bytes(), name).map_err(text).unwrap();
        vm.run(1_000_000).map_err(text).unwrap();
        let call = |vm: &mut Vm, function: &CStr, args: &[Arg]| {
            assert!(vm.find(function).unwrap());
            vm.call(args, true, 1_000_000).map_err(text).unwrap()
        };
        call(&mut vm, c"init", &[Arg::Integer(0)]);
        vm.collect();
        let mut most = 0;
        for i in 0..400 {
            if i % 7 == 0 {
                call(&mut vm, c"event", &[Arg::Integer(i % 5), Arg::Number(0.0), Arg::Number(0.0)]);
            }
            let y = libc::math("sinf", i as f32 / 30.0, 0.0).unwrap();
            call(&mut vm, c"update", &[Arg::Number(0.033), Arg::Number(0.0), Arg::Number(y), Arg::Boolean(true)]);
            call(&mut vm, c"draw", &[]);
            most = most.max(vm.memory());
        }
        say!("{name:?} ok, at most {most} bytes");
    }
}

/// Runs after all lines, with the games to play. Returns 0 if everything passed.
///
/// # Safety
/// See [`games`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn finish(files: *const c_char) -> i32 {
    // SAFETY: one thread, and promised by the caller.
    unsafe {
        let [lines, failed, inexact] = COUNTS;
        say!("{lines} lines, {failed} differ, {inexact} math results are 1 or 2 units off");
        if *files != 0 {
            errors();
            deep_calls();
            say!("the games used {} bytes of stack", stack_of(|_| games(files)));
        }
        i32::from(failed > 0)
    }
}
