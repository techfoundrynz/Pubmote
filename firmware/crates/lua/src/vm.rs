use alloc::{boxed::Box, vec::Vec};
use core::{
    ffi::{CStr, c_char, c_int, c_uint, c_void},
    marker::PhantomData,
    ptr::NonNull,
};

#[repr(C)]
struct State(c_void);
type CFunction = unsafe extern "C" fn(*mut State) -> c_int;
type Hook = unsafe extern "C" fn(*mut State, *mut c_void);
type Alloc = unsafe extern "C" fn(*mut c_void, *mut c_void, usize, usize) -> *mut c_void;

unsafe extern "C" {
    fn lua_newstate(alloc: Alloc, ud: *mut c_void, seed: c_uint) -> *mut State;
    fn lua_close(l: *mut State);
    fn lua_getallocf(l: *mut State, ud: *mut *mut c_void) -> *const c_void;
    fn lua_sethook(l: *mut State, hook: Hook, mask: c_int, count: c_int);
    fn lua_pcallk(l: *mut State, args: c_int, results: c_int, handler: c_int, ctx: isize, k: *const c_void) -> c_int;
    fn luaL_loadbufferx(
        l: *mut State,
        text: *const c_char,
        size: usize,
        name: *const c_char,
        mode: *const c_char,
    ) -> c_int;
    fn lua_gc(l: *mut State, what: c_int, ...) -> c_int;
    fn lua_gettop(l: *mut State) -> c_int;
    fn lua_settop(l: *mut State, index: c_int);
    fn lua_type(l: *mut State, index: c_int) -> c_int;
    fn lua_toboolean(l: *mut State, index: c_int) -> c_int;
    fn lua_tointegerx(l: *mut State, index: c_int, ok: *mut c_int) -> i32;
    fn lua_tonumberx(l: *mut State, index: c_int, ok: *mut c_int) -> f32;
    fn lua_tolstring(l: *mut State, index: c_int, size: *mut usize) -> *const c_char;
    fn lua_numbertocstring(l: *mut State, index: c_int, out: *mut c_char) -> c_uint;
    fn lua_rawlen(l: *mut State, index: c_int) -> u32;
    fn lua_rawgeti(l: *mut State, index: c_int, n: i32) -> c_int;
    fn lua_pushboolean(l: *mut State, value: c_int);
    fn lua_pushinteger(l: *mut State, value: i32);
    fn lua_pushnumber(l: *mut State, value: f32);
    fn lua_pushlightuserdata(l: *mut State, value: *const c_void);
    fn lua_pushcclosure(l: *mut State, function: CFunction, upvalues: c_int);

    // c/shim.c
    fn pm_lua_bootstrap(l: *mut State) -> c_int;
    fn pm_lua_get_global(l: *mut State) -> c_int;
    fn pm_lua_hook(l: *mut State, ar: *mut c_void);
}
const MASK_COUNT: c_int = 1 << 3;
const GC_COLLECT: c_int = 2;
/// Slots in `c/shim.c`.
const MAX_FUNCTIONS: usize = 16;
/// `LUA_N2SBUFFSZ`.
const NUMBER_TEXT: usize = 64;

/// Lua's basic types, with the values of `lua_type`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(i32)]
pub enum Type {
    None = -1,
    Nil,
    Boolean,
    LightUserdata,
    Number,
    String,
    Table,
    Function,
    Userdata,
    Thread,
}

/// Why a host function failed. Becomes a Lua error with the usual text.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Failure {
    /// `luaL_error`.
    Message(&'static CStr),
    /// `luaL_argerror`: "bad argument #1 to 'rect' (out of range)".
    Argument(i32, &'static CStr),
    /// `luaL_typeerror`: "... (number expected, got nil)".
    WrongType(i32, &'static CStr),
}
#[repr(C)]
struct RawFailure {
    kind: c_int,
    arg: c_int,
    text: *const c_char,
}

/// A function of the `game` table. Returns the number of pushed results.
pub type Function = fn(&mut Args) -> Result<usize, Failure>;

pub struct Config {
    /// Limit for all memory of the VM, in bytes.
    pub budget: usize,
    /// Reallocates: `(old block or null, old size, new size)`. A new size of 0
    /// frees. The result is aligned to 8 bytes, or null.
    pub realloc: unsafe fn(*mut u8, usize, usize) -> *mut u8,
    pub now_us: fn() -> i64,
    pub random: fn() -> u32,
    /// The lowest address of the stack of the thread that uses the VM. A script that calls too deep gets an error
    /// before it is full. 0 for no limit but that of Lua.
    pub stack_end: usize,
    /// The `game` table, at most 16 functions.
    pub functions: &'static [(&'static CStr, Function)],
}

/// Data the C callbacks need; its address is the allocator's user data.
struct Shared {
    config: Config,
    allocated: usize,
    hooks_left: i32,
    deadline: i64,
}

pub struct Vm {
    state: NonNull<State>,
    shared: NonNull<Shared>,
}

/// # Safety
/// `l` is a state made by [`Vm::new`]. The reference must not outlive the
/// calling function, and no other may exist meanwhile.
unsafe fn shared<'a>(l: *mut State) -> &'a mut Shared {
    let mut ud = core::ptr::null_mut();
    // SAFETY: the user data is the `Shared` box of the `Vm`.
    unsafe {
        lua_getallocf(l, &mut ud);
        &mut *ud.cast()
    }
}

unsafe extern "C" fn allocate(ud: *mut c_void, block: *mut c_void, old: usize, new: usize) -> *mut c_void {
    // SAFETY: `ud` is the `Shared` box; Lua calls this from `Vm` methods only.
    let shared = unsafe { &mut *ud.cast::<Shared>() };
    // Without a block, `old` is a type tag.
    let old = if block.is_null() { 0 } else { old };
    let budget = shared.config.budget;
    if new > 0 && (new > budget || shared.allocated - old > budget - new) {
        return core::ptr::null_mut();
    }
    if new == 0 && block.is_null() {
        return core::ptr::null_mut();
    }
    // SAFETY: Lua passes back its blocks with their right size.
    let next = unsafe { (shared.config.realloc)(block.cast(), old, new) };
    if new == 0 || !next.is_null() {
        shared.allocated = shared.allocated - old + new;
    }
    next.cast()
}

#[unsafe(no_mangle)]
unsafe extern "C" fn pm_lua_over_budget(l: *mut State) -> c_int {
    // SAFETY: called by the hook of a running `Vm`.
    let shared = unsafe { shared(l) };
    shared.hooks_left -= 1;
    (shared.hooks_left <= 0 || (shared.config.now_us)() > shared.deadline) as c_int
}
#[unsafe(no_mangle)]
unsafe extern "C" fn pm_lua_stack_end(l: *mut State) -> usize {
    // SAFETY: called by the interpreter of a `Vm`.
    unsafe { shared(l).config.stack_end }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn pm_lua_seed(l: *mut State) -> c_uint {
    // SAFETY: called by library functions of a running `Vm`.
    unsafe { (shared(l).config.random)() }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn pm_lua_dispatch(l: *mut State, slot: c_int, failure: *mut RawFailure) -> c_int {
    // SAFETY: called by the `game` functions of a running `Vm`; `failure` is a
    // local variable in the C shim.
    unsafe {
        let function = shared(l).config.functions[slot as usize].1;
        let mut args = Args { state: l, given: lua_gettop(l), _not_send: PhantomData };
        let (kind, arg, text) = match function(&mut args) {
            Ok(results) => return results as c_int,
            Err(Failure::Message(text)) => (0, 0, text),
            Err(Failure::Argument(arg, text)) => (1, arg, text),
            Err(Failure::WrongType(arg, name)) => (2, arg, name),
        };
        *failure = RawFailure { kind, arg, text: text.as_ptr() };
        -1
    }
}

/// The Lua stack during a call of a host function. Positive indexes are the
/// arguments, negative ones count from the top. Nothing here raises a Lua error.
pub struct Args {
    state: *mut State,
    /// Number of arguments.
    given: i32,
    _not_send: PhantomData<*mut ()>,
}
impl Args {
    /// Index of the last value (`lua_gettop`).
    pub fn top(&self) -> i32 {
        // SAFETY: the state is valid for the whole call, here and below. Reading
        // a missing argument is allowed and gives `Type::None`.
        unsafe { lua_gettop(self.state) }
    }
    /// Lua guarantees 20 free stack slots in addition to the arguments.
    fn check_space(&self) {
        assert!(self.top() - self.given < 20);
    }
    pub fn kind(&self, index: i32) -> Type {
        use Type::*;
        // SAFETY: see `top`.
        let raw = unsafe { lua_type(self.state, index) };
        *[Nil, Boolean, LightUserdata, Number, String, Table, Function, Userdata, Thread]
            .get(raw as usize)
            .unwrap_or(&None)
    }
    pub fn is_none_or_nil(&self, index: i32) -> bool {
        matches!(self.kind(index), Type::None | Type::Nil)
    }
    pub fn check_table(&self, index: i32) -> Result<(), Failure> {
        if self.kind(index) == Type::Table { Ok(()) } else { Err(Failure::WrongType(index, c"table")) }
    }
    /// `luaL_checkinteger`.
    pub fn integer(&self, index: i32) -> Result<i32, Failure> {
        let mut ok = 0;
        // SAFETY: see `top`.
        let value = unsafe { lua_tointegerx(self.state, index, &mut ok) };
        if ok != 0 {
            Ok(value)
        } else if self.number(index).is_ok() {
            Err(Failure::Argument(index, c"number has no integer representation"))
        } else {
            Err(Failure::WrongType(index, c"number"))
        }
    }
    /// `luaL_checknumber`.
    pub fn number(&self, index: i32) -> Result<f32, Failure> {
        let mut ok = 0;
        // SAFETY: see `top`.
        let value = unsafe { lua_tonumberx(self.state, index, &mut ok) };
        if ok != 0 { Ok(value) } else { Err(Failure::WrongType(index, c"number")) }
    }
    pub fn boolean(&self, index: i32) -> bool {
        // SAFETY: see `top`.
        unsafe { lua_toboolean(self.state, index) != 0 }
    }
    /// `luaL_checklstring`: passes the bytes of a string or number to `read`.
    pub fn text<R>(&self, index: i32, read: impl FnOnce(&[u8]) -> Result<R, Failure>) -> Result<R, Failure> {
        match self.kind(index) {
            Type::String => {
                let mut size = 0;
                // SAFETY: it is a string, so this neither converts nor allocates,
                // and it stays on the stack while `read` runs.
                let bytes = unsafe {
                    let start = lua_tolstring(self.state, index, &mut size);
                    core::slice::from_raw_parts(start.cast::<u8>(), size)
                };
                read(bytes)
            }
            Type::Number => {
                let mut buffer = [0u8; NUMBER_TEXT];
                // SAFETY: the buffer has the size Lua asks for. The result counts
                // the final NUL.
                let size = unsafe { lua_numbertocstring(self.state, index, buffer.as_mut_ptr().cast()) };
                read(&buffer[..(size as usize).max(1) - 1])
            }
            _ => Err(Failure::WrongType(index, c"string")),
        }
    }
    pub fn raw_len(&self, index: i32) -> u32 {
        // SAFETY: see `top`.
        unsafe { lua_rawlen(self.state, index) }
    }
    /// Pushes `table[n]`. The value at `index` must be a table.
    pub fn push_element(&mut self, index: i32, n: i32) {
        assert!(self.kind(index) == Type::Table);
        self.check_space();
        // SAFETY: a table, and there is a free stack slot.
        unsafe {
            lua_rawgeti(self.state, index, n);
        }
    }
    pub fn pop(&mut self, count: i32) {
        assert!((0..=self.top()).contains(&count));
        // SAFETY: only removes values that exist.
        unsafe { lua_settop(self.state, -count - 1) }
    }
    pub fn push_integer(&mut self, value: i32) {
        self.check_space();
        // SAFETY: there is a free stack slot, here and below.
        unsafe { lua_pushinteger(self.state, value) }
    }
    pub fn push_number(&mut self, value: f32) {
        self.check_space();
        // SAFETY: as above.
        unsafe { lua_pushnumber(self.state, value) }
    }
    pub fn push_boolean(&mut self, value: bool) {
        self.check_space();
        // SAFETY: as above.
        unsafe { lua_pushboolean(self.state, value.into()) }
    }
}

/// An argument for [`Vm::call`].
#[derive(Clone, Copy, Debug)]
pub enum Arg {
    Integer(i32),
    Number(f32),
    Boolean(bool),
}

impl Vm {
    /// `None` when out of memory.
    pub fn new(config: Config) -> Option<Vm> {
        assert!(config.functions.len() <= MAX_FUNCTIONS);
        let seed = (config.random)();
        let shared = NonNull::from(Box::leak(Box::new(Shared { config, allocated: 0, hooks_left: 0, deadline: 0 })));
        // SAFETY: `shared` lives until the state is closed.
        match NonNull::new(unsafe { lua_newstate(allocate, shared.as_ptr().cast(), seed) }) {
            Some(state) => Some(Vm { state, shared }),
            None => {
                // SAFETY: made by `Box::leak` above, and nothing else has it.
                drop(unsafe { Box::from_raw(shared.as_ptr()) });
                None
            }
        }
    }

    /// Bytes in use.
    pub fn memory(&self) -> usize {
        // SAFETY: no Lua code runs now, so there is no other reference.
        unsafe { self.shared.as_ref().allocated }
    }

    /// Opens the libraries games may use and adds the `game` table.
    pub fn bootstrap(&mut self, time_us: i64) -> Result<(), Vec<u8>> {
        // SAFETY: no Lua code runs now, so there is no other reference.
        let functions = unsafe { self.shared.as_ref().config.functions };
        let mut names = [core::ptr::null::<c_char>(); MAX_FUNCTIONS + 1];
        for (name, function) in names.iter_mut().zip(functions) {
            *name = function.0.as_ptr();
        }
        let l = self.state.as_ptr();
        // SAFETY: `names` outlives the call and ends with a null pointer.
        unsafe {
            lua_pushcclosure(l, pm_lua_bootstrap, 0);
            lua_pushlightuserdata(l, names.as_ptr().cast());
        }
        self.protected_call(1, 0, time_us)
    }

    /// Loads source text and leaves it as a function on the stack.
    pub fn load(&mut self, source: &[u8], name: &CStr) -> Result<(), Vec<u8>> {
        // SAFETY: the buffer is only read during the call.
        let status = unsafe {
            luaL_loadbufferx(self.state.as_ptr(), source.as_ptr().cast(), source.len(), name.as_ptr(), c"t".as_ptr())
        };
        if status == 0 { Ok(()) } else { Err(self.take_error()) }
    }

    /// Runs the function that [`Vm::load`] left.
    pub fn run(&mut self, time_us: i64) -> Result<(), Vec<u8>> {
        self.protected_call(0, 0, time_us)
    }

    /// Pushes a global function. False if there is none.
    pub fn find(&mut self, name: &CStr) -> Result<bool, Vec<u8>> {
        let l = self.state.as_ptr();
        // SAFETY: `name` outlives the call. It runs protected because a new
        // string may not fit into the memory limit.
        unsafe {
            lua_pushcclosure(l, pm_lua_get_global, 0);
            lua_pushlightuserdata(l, name.as_ptr().cast());
            if lua_pcallk(l, 1, 1, 0, 0, core::ptr::null()) != 0 {
                return Err(self.take_error());
            }
            Ok(lua_type(l, -1) == Type::Function as c_int)
        }
    }

    /// Calls the function that [`Vm::find`] left. With `answer`, returns false
    /// only if the function returned `false`; otherwise its results are dropped.
    pub fn call(&mut self, args: &[Arg], answer: bool, time_us: i64) -> Result<bool, Vec<u8>> {
        assert!(args.len() <= 8);
        let l = self.state.as_ptr();
        for arg in args {
            // SAFETY: a few values fit into the guaranteed 20 free slots.
            unsafe {
                match *arg {
                    Arg::Integer(v) => lua_pushinteger(l, v),
                    Arg::Number(v) => lua_pushnumber(l, v),
                    Arg::Boolean(v) => lua_pushboolean(l, v.into()),
                }
            }
        }
        self.protected_call(args.len() as c_int, answer.into(), time_us)?;
        if !answer {
            return Ok(true);
        }
        // SAFETY: the call left one result, which is removed here.
        unsafe {
            let changed = lua_type(l, -1) != Type::Boolean as c_int || lua_toboolean(l, -1) != 0;
            lua_settop(l, -2);
            Ok(changed)
        }
    }

    /// Runs a full garbage collection.
    pub fn collect(&mut self) {
        // SAFETY: games have no finalizers, so this cannot raise an error.
        unsafe {
            lua_gc(self.state.as_ptr(), GC_COLLECT);
        }
    }

    /// 200,000 instructions per call, also limited by time.
    fn protected_call(&mut self, args: c_int, results: c_int, time_us: i64) -> Result<(), Vec<u8>> {
        let l = self.state.as_ptr();
        // SAFETY: the function and its arguments are on the stack; the reference
        // to `Shared` ends before Lua runs.
        unsafe {
            let shared = self.shared.as_mut();
            shared.hooks_left = 200;
            shared.deadline = (shared.config.now_us)() + time_us;
            lua_sethook(l, pm_lua_hook, MASK_COUNT, 1000);
            if lua_pcallk(l, args, results, 0, 0, core::ptr::null()) == 0 {
                return Ok(());
            }
        }
        Err(self.take_error())
    }

    /// The error value, up to a NUL byte.
    fn take_error(&mut self) -> Vec<u8> {
        let l = self.state.as_ptr();
        // SAFETY: a failed call leaves one value. The string is copied before it
        // is removed.
        unsafe {
            let message = if lua_type(l, -1) == Type::String as c_int {
                CStr::from_ptr(lua_tolstring(l, -1, core::ptr::null_mut())).to_bytes()
            } else {
                b"callback failed"
            }
            .to_vec();
            lua_settop(l, -2);
            message
        }
    }
}
impl Drop for Vm {
    fn drop(&mut self) {
        // SAFETY: the state is closed once, then nothing uses `shared` any more.
        unsafe {
            lua_close(self.state.as_ptr());
            drop(Box::from_raw(self.shared.as_ptr()));
        }
    }
}
