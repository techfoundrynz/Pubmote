//! The limits and error texts of the Lua VM, as games see them.
mod common;
use common::*;
use pm_lua::{Arg, Args, Failure, Function, Vm};
use std::{cell::Cell, ffi::CStr};

/// Runs `source` and returns the error of `run()`, or "".
fn error_of(source: &str) -> String {
    match Game::from_source(&format!("function init() {source} end"), 0) {
        Ok(_) => String::new(),
        Err(error) => error,
    }
}
fn holds(condition: &str) {
    assert_eq!(error_of(&format!("if not ({condition}) then error('no: ' .. tostring(1/3)) end")), "", "{condition}");
}

#[test]
fn numbers_are_32_bit_and_print_as_games_expect() {
    let _g = pm_hal::fake::start();
    holds("math.maxinteger == 2147483647 and math.maxinteger + 1 == math.mininteger");
    holds("tostring(0.1) == '0.1' and tostring(1 / 3) == '0.333333343' and tostring(1.0) == '1.0'");
    holds("tostring(1e10) == '1e+10' and tostring(1/0) == 'inf' and tostring(-1/0) == '-inf'");
    holds("string.format('%.2f %5d %-4s| %x %q', 2.345, 42, 'ab', 255, 'a\\n') == '2.35    42 ab  | ff \"a\\\\\\n\"'");
    holds("string.format('%.20f', 0.5) == '0.50000000000000000000'");
    holds("tonumber('0x10') == 16 and tonumber('1e2') == 100.0 and tonumber('12a') == nil");
    holds("tonumber('2147483648') == 2147483648.0");
    holds("7 // 2 == 3 and -7 // 2 == -4 and -7 % 3 == 2 and 7.5 // 2 == 3.0 and 2 ^ 10 == 1024.0");
    holds("math.floor(-0.5) == -1 and math.ceil(0.5) == 1 and math.sqrt(16) == 4.0 and math.type(1) == 'integer'");
    holds("('héllo'):upper() == 'HéLLO' and #'é' == 2");
    holds("('a1b22'):gsub('%d+', '#') == 'a#b#' and ('x=1'):match('(%w)=(%w)') == 'x'");
}

#[test]
fn only_the_safe_libraries_exist() {
    let _g = pm_hal::fake::start();
    for name in [
        "dofile",
        "loadfile",
        "load",
        "collectgarbage",
        "pcall",
        "xpcall",
        "print",
        "warn",
        "setmetatable",
        "getmetatable",
        "io",
        "os",
        "debug",
        "package",
        "require",
        "coroutine",
        "utf8",
        "string.dump",
    ] {
        holds(&format!("{name} == nil"));
    }
    for name in ["assert", "error", "ipairs", "pairs", "next", "select", "tostring", "tonumber", "type", "rawget"] {
        holds(&format!("type({name}) == 'function'"));
    }
    holds("type(math.sin) == 'function' and type(table.insert) == 'function' and type(string.format) == 'function'");
}

#[test]
fn loading_accepts_source_text_only() {
    let _g = pm_hal::fake::start();
    let mut vm = Vm::new(config(API)).unwrap();
    vm.bootstrap(SECOND).unwrap();
    let error = |r: Result<(), Vec<u8>>| String::from_utf8(r.unwrap_err()).unwrap();
    assert_eq!(error(vm.load(b"\x1bLua", c"game")), "attempt to load a binary chunk (mode is 't')");
    assert_eq!(error(vm.load(b"x = = 1", c"flappy")), "[string \"flappy\"]:1: unexpected symbol near '='");
    vm.load(b"x = 1", c"game").unwrap();
    vm.run(SECOND).unwrap();
}

#[test]
fn memory_limit_stops_the_game_and_everything_is_freed() {
    let _g = pm_hal::fake::start();
    thread_local! { static HELD: Cell<isize> = const { Cell::new(0) }; }
    unsafe fn counted(block: *mut u8, old: usize, new: usize) -> *mut u8 {
        // SAFETY: as for `system_memory`.
        let next = unsafe { system_memory(block, old, new) };
        HELD.set(HELD.get() + new as isize - old as isize);
        next
    }
    let mut vm = Vm::new(pm_lua::Config { realloc: counted, ..config(API) }).unwrap();
    vm.bootstrap(SECOND).unwrap();
    vm.load(b"local t = {} for i = 1, 1e9 do t[i] = {i} end", c"game").unwrap();
    assert_eq!(vm.run(SECOND).unwrap_err(), b"not enough memory");
    assert!(vm.memory() <= 256 * 1024);
    assert_eq!(HELD.get(), vm.memory() as isize);
    // The VM still works.
    vm.collect();
    assert!(vm.memory() < 64 * 1024);
    vm.load(b"x = 1", c"game").unwrap();
    vm.run(SECOND).unwrap();
    drop(vm);
    assert_eq!(HELD.get(), 0);
}

#[test]
fn time_limit_stops_the_game() {
    let _g = pm_hal::fake::start();
    thread_local! { static NOW: Cell<i64> = const { Cell::new(0) }; }
    let now_us = || {
        NOW.set(NOW.get() + 3000);
        NOW.get()
    };
    let mut vm = Vm::new(pm_lua::Config { now_us, ..config(API) }).unwrap();
    vm.bootstrap(20_000).unwrap();
    vm.load(b"while true do end", c"game").unwrap();
    let start = NOW.get();
    assert_eq!(vm.run(20_000).unwrap_err(), b"Game exceeded execution budget");
    // One reading at the start, then one for each 1000 instructions.
    assert_eq!(NOW.get() - start, 3000 * 8);
}

#[test]
fn host_function_errors_have_the_usual_texts() {
    let _g = pm_hal::fake::start();
    fn integer(args: &mut Args) -> Result<usize, Failure> {
        args.integer(1).map(|_| 0)
    }
    fn number(args: &mut Args) -> Result<usize, Failure> {
        args.number(2).map(|_| 0)
    }
    fn table(args: &mut Args) -> Result<usize, Failure> {
        args.check_table(1)?;
        args.push_element(1, 1);
        args.check_table(-1).map(|_| 0)
    }
    fn message(_: &mut Args) -> Result<usize, Failure> {
        Err(Failure::Message(c"Drawing budget exceeded"))
    }
    fn range(_: &mut Args) -> Result<usize, Failure> {
        Err(Failure::Argument(5, c"out of range"))
    }
    fn text(args: &mut Args) -> Result<usize, Failure> {
        let size = args.text(1, |text| Ok(text.len()))?;
        args.push_integer(size as i32);
        Ok(1)
    }
    const API: &[(&CStr, Function)] = &[
        (c"integer", integer),
        (c"number", number),
        (c"table", table),
        (c"message", message),
        (c"range", range),
        (c"text", text),
    ];
    let mut vm = Vm::new(config(API)).unwrap();
    vm.bootstrap(SECOND).unwrap();
    let mut error = |source: &str| {
        vm.load(source.as_bytes(), c"g").unwrap();
        vm.run(SECOND).err().map(|e| String::from_utf8(e).unwrap()).unwrap_or_default()
    };
    assert_eq!(
        error("game.integer()"),
        "[string \"g\"]:1: bad argument #1 to 'integer' (number expected, got no value)"
    );
    assert_eq!(
        error("game.integer(1.5)"),
        "[string \"g\"]:1: bad argument #1 to 'integer' (number has no integer representation)"
    );
    assert_eq!(error("game.integer('7') game.integer(2.0)"), "");
    assert_eq!(
        error("game.number(1, {})"),
        "[string \"g\"]:1: bad argument #2 to 'number' (number expected, got table)"
    );
    assert_eq!(
        error("game.table({1})"),
        "[string \"g\"]:1: bad extra argument #-1 to 'table' (table expected, got number)"
    );
    assert_eq!(error("\ngame.message()"), "[string \"g\"]:2: Drawing budget exceeded");
    assert_eq!(error("game.range()"), "[string \"g\"]:1: bad argument #5 to 'range' (out of range)");
    assert_eq!(error("assert(game.text('a\\0b') == 3 and game.text(12) == 2 and game.text(1.5) == 3)"), "");
}

#[test]
fn many_arguments_leave_room_for_the_host() {
    let _g = pm_hal::fake::start();
    fn deep(args: &mut Args) -> Result<usize, Failure> {
        args.check_table(1)?;
        for _ in 0..3 {
            args.push_element(-1, 1);
        }
        args.pop(3);
        args.push_integer(args.top());
        Ok(1)
    }
    const API: &[(&CStr, Function)] = &[(c"deep", deep)];
    let mut vm = Vm::new(config(API)).unwrap();
    vm.bootstrap(SECOND).unwrap();
    vm.load(b"local t = {{{1}}} assert(game.deep(t, 2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24, t) == 25)", c"g")
        .unwrap();
    vm.run(SECOND).unwrap();
}

#[test]
fn a_missing_global_is_reported() {
    let _g = pm_hal::fake::start();
    let mut vm = Vm::new(config(API)).unwrap();
    vm.bootstrap(SECOND).unwrap();
    vm.load(b"x = 1 function answer(v) return v end", c"g").unwrap();
    vm.run(SECOND).unwrap();
    assert_eq!(vm.find(c"draw"), Ok(false));
    assert_eq!(vm.find(c"x"), Ok(false));
    for (value, changed) in [(Arg::Boolean(false), false), (Arg::Boolean(true), true), (Arg::Integer(0), true)] {
        assert_eq!(vm.find(c"answer"), Ok(true));
        assert_eq!(vm.call(&[value], true, SECOND), Ok(changed));
    }
}

/// Nested calls need C stack. A script must not fill the one of its thread, which would crash the remote.
/// `firmware/tests/tools/lua_xtensa` measures it with the frames of the device.
#[test]
fn deep_calls_end_with_an_error_before_the_stack_is_full() {
    let scripts = [
        "local function r() string.gsub('a', 'a', r) end r()".to_string(),
        "local function r() table.sort({2, 1, 3}, r) end r()".to_string(),
        format!("x = {}1{}", "{".repeat(190), "}".repeat(190)),
        format!("{}{}", "x = function() ".repeat(190), "end ".repeat(190)),
    ];
    for script in scripts {
        let here = 0u8;
        // Lua keeps 13 KB free, so this leaves it 19 KB.
        let stack_end = &raw const here as usize - 32 * 1024;
        let mut vm = Vm::new(pm_lua::Config { stack_end, ..config(API) }).unwrap();
        vm.bootstrap(1_000_000).unwrap();
        let mut run = |script: &str| vm.load(script.as_bytes(), c"g").and_then(|()| vm.run(1_000_000));
        let error = String::from_utf8(run(&script).unwrap_err()).unwrap();
        assert!(error.contains("C stack overflow"), "{error}");
        run("assert(string.rep('a', 3) == 'aaa')").unwrap();
    }
    // Without the limit, these patterns and scripts are fine, as before.
    let mut vm = Vm::new(config(API)).unwrap();
    vm.bootstrap(1_000_000).unwrap();
    let script =
        format!("x = {}1{}  assert(string.find('b', string.rep('a?', 90) .. 'b'))", "{".repeat(90), "}".repeat(90));
    vm.load(script.as_bytes(), c"g").and_then(|()| vm.run(1_000_000)).unwrap();
}
