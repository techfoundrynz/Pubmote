//! Records what a panel would receive, and can hold back transfers to find torn buffers.
use crate::{
    EspErr, EspResult,
    lcd_types::{Bus, OPCODE_COLOR, OPCODE_READ, OPCODE_WRITE, Wires},
};
use alloc::{boxed::Box, vec::Vec};
use std::sync::{Condvar, Mutex};

/// A pixel buffer that the DMA can read. The bus owns it during a transfer.
pub struct Chunk(Vec<u64>, usize);
impl Chunk {
    /// `None` when out of memory.
    pub fn new(bytes: usize) -> Option<Chunk> {
        Some(Chunk(std::vec![0; bytes.div_ceil(8)], bytes))
    }
    /// The same in PSRAM.
    pub fn in_psram(bytes: usize) -> Option<Chunk> {
        Chunk::new(bytes)
    }
}
impl core::ops::Deref for Chunk {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        // SAFETY: the vector holds at least `1` bytes, all initialized.
        unsafe { core::slice::from_raw_parts(self.0.as_ptr().cast(), self.1) }
    }
}
impl core::ops::DerefMut for Chunk {
    fn deref_mut(&mut self) -> &mut [u8] {
        // SAFETY: as above, and `&mut self` makes the slice unique.
        unsafe { core::slice::from_raw_parts_mut(self.0.as_mut_ptr().cast(), self.1) }
    }
}

/// One transaction on the bus.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Op {
    /// Header (one byte with a DC line, four bytes on QSPI) and the bytes that follow it.
    Write(Vec<u8>, Vec<u8>),
    /// Header and number of bytes read.
    Read(Vec<u8>, usize),
    /// Header and pixel bytes.
    Color(Vec<u8>, Vec<u8>),
}
type Reader = Box<dyn FnMut(u8, &mut [u8]) + Send>;
struct State {
    bus: Option<Bus>,
    ops: Vec<(i64, Op)>,
    record: bool,
    sent: Option<Chunk>,
    done: bool,
    completion: fake::Completion,
    fail_color: u32,
    read: Option<Reader>,
    panel: Option<fake::Panel>,
}
static STATE: Mutex<State> = Mutex::new(State {
    bus: None,
    ops: Vec::new(),
    record: true,
    sent: None,
    done: false,
    completion: fake::Completion::OnWait,
    fail_color: 0,
    read: None,
    panel: None,
});
impl State {
    fn push(&mut self, op: Op) {
        self.ops.push((super::time::now_ms(), op));
    }
}
static CHANGED: Condvar = Condvar::new();

fn header(bus: &Bus, opcode: u8, cmd: u8) -> Vec<u8> {
    match bus.wires {
        Wires::Spi { .. } => std::vec![cmd],
        Wires::Quad { .. } => std::vec![opcode, 0, cmd, 0],
    }
}

/// The bus, owned by the panel driver.
pub struct Lcd(());
impl Lcd {
    /// Starts the bus. There can be only one.
    pub fn new(bus: &Bus) -> EspResult<Lcd> {
        let mut s = STATE.lock().unwrap();
        if s.bus.is_some() {
            return Err(EspErr::INVALID_STATE);
        }
        s.bus = Some(*bus);
        Ok(Lcd(()))
    }
    /// Sends a command with its parameters. Waits for a pixel transfer to end first.
    pub fn tx_param(&mut self, cmd: u8, params: &[u8]) -> EspResult {
        let mut s = STATE.lock().unwrap();
        let bus = s.bus.ok_or(EspErr::INVALID_STATE)?;
        s.done |= s.sent.is_some();
        if s.record {
            s.push(Op::Write(header(&bus, OPCODE_WRITE, cmd), params.to_vec()));
        }
        if let Some(panel) = &mut s.panel {
            panel.command(cmd, params);
        }
        Ok(())
    }
    /// Sends a command and reads its answer.
    pub fn rx_param(&mut self, cmd: u8, out: &mut [u8]) -> EspResult {
        let mut s = STATE.lock().unwrap();
        let bus = s.bus.ok_or(EspErr::INVALID_STATE)?;
        s.done |= s.sent.is_some();
        let len = out.len();
        s.push(Op::Read(header(&bus, OPCODE_READ, cmd), len));
        match &mut s.read {
            Some(read) => read(cmd, out),
            None => out.fill(0),
        }
        Ok(())
    }
    /// Starts to send `len` bytes of `chunk` and returns at once. [`Lcd::take_done`] gives the chunk back.
    /// Only one transfer may be in progress.
    pub fn tx_color(&mut self, cmd: u8, chunk: Chunk, len: usize) -> Result<(), (EspErr, Chunk)> {
        let mut s = STATE.lock().unwrap();
        let Some(bus) = s.bus else { return Err((EspErr::INVALID_STATE, chunk)) };
        if s.sent.is_some() {
            return Err((EspErr::INVALID_STATE, chunk));
        }
        if len == 0 || len > chunk.len() {
            return Err((EspErr::INVALID_SIZE, chunk));
        }
        if s.fail_color > 0 {
            s.fail_color -= 1;
            return Err((EspErr::NO_MEM, chunk));
        }
        if s.record {
            s.push(Op::Color(header(&bus, OPCODE_COLOR, cmd), chunk[..len].to_vec()));
        }
        if let Some(panel) = &mut s.panel {
            panel.pixels(&chunk[..len]);
        }
        s.sent = Some(chunk);
        s.done = s.completion == fake::Completion::Immediate;
        CHANGED.notify_all();
        Ok(())
    }
    /// Waits for the pixel transfer to end. After the timeout the transfer is given up: the second
    /// value is false, and the chunk comes back all the same. `None` if nothing was sent.
    pub fn take_done(&mut self, timeout_ms: u32) -> Option<(Chunk, bool)> {
        let mut s = STATE.lock().unwrap();
        s.sent.as_ref()?;
        s.done |= s.completion == fake::Completion::OnWait;
        if !s.done && timeout_ms > 0 {
            if super::time::fake::is_manual() {
                drop(s);
                super::time::fake::advance_ms(timeout_ms as u64);
                s = STATE.lock().unwrap();
            } else {
                let limit = std::time::Duration::from_millis(timeout_ms as u64);
                s = CHANGED.wait_timeout_while(s, limit, |s| !s.done).unwrap().0;
            }
        }
        let done = core::mem::take(&mut s.done);
        s.sent.take().map(|chunk| (chunk, done))
    }
    /// True while the DMA may still read a chunk.
    pub fn is_busy(&self) -> bool {
        fake::is_busy()
    }
}
impl Drop for Lcd {
    /// A transfer in progress is cancelled.
    fn drop(&mut self) {
        let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
        (s.bus, s.sent) = (None, None);
    }
}

pub mod fake {
    pub use super::Op;
    use super::*;

    /// When a pixel transfer ends, if the test does not call [`finish`] before.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Completion {
        Immediate,
        /// When somebody waits for it: the slowest panel that still works.
        OnWait,
        Never,
    }
    /// The panel memory: 16-bit pixels, big endian on the wire. Windows outside of it fail.
    #[derive(Clone)]
    pub struct Panel {
        pub width: usize,
        pub height: usize,
        /// Column and row of the first visible pixel.
        pub gap: (usize, usize),
        pub pixels: Vec<u16>,
        /// Inclusive bounds, as sent.
        pub window: [usize; 4],
        pub draws: usize,
        pub on: bool,
        pub asleep: bool,
    }
    impl Panel {
        pub(super) fn command(&mut self, cmd: u8, p: &[u8]) {
            let pair = || (u16::from_be_bytes([p[0], p[1]]) as usize, u16::from_be_bytes([p[2], p[3]]) as usize);
            match cmd {
                0x2A => (self.window[0], self.window[2]) = pair(),
                0x2B => (self.window[1], self.window[3]) = pair(),
                0x10 => self.asleep = true,
                0x11 => self.asleep = false,
                0x28 => self.on = false,
                0x29 => self.on = true,
                _ => {}
            }
        }
        pub(super) fn pixels(&mut self, data: &[u8]) {
            let [x0, y0, x1, y1] = self.window;
            let (x0, x1) = (x0 - self.gap.0, x1 - self.gap.0);
            let (y0, y1) = (y0 - self.gap.1, y1 - self.gap.1);
            assert!(x1 < self.width && y1 < self.height, "window {x0},{y0} to {x1},{y1} is outside of the panel");
            let width = x1 - x0 + 1;
            assert_eq!(data.len(), width * (y1 - y0 + 1) * 2, "pixel data does not fill the window");
            for (row, line) in data.chunks(width * 2).enumerate() {
                for (col, px) in line.chunks(2).enumerate() {
                    self.pixels[(y0 + row) * self.width + x0 + col] = u16::from_be_bytes([px[0], px[1]]);
                }
            }
            self.draws += 1;
        }
    }

    pub fn reset() {
        let mut s = STATE.lock().unwrap();
        *s = State {
            bus: None,
            ops: Vec::new(),
            record: true,
            sent: None,
            done: false,
            completion: fake::Completion::OnWait,
            fail_color: 0,
            read: None,
            panel: None,
        };
    }
    /// True while a transfer has not ended.
    pub fn is_busy() -> bool {
        let s = STATE.lock().unwrap();
        s.sent.is_some() && !s.done
    }
    pub fn bus() -> Option<Bus> {
        STATE.lock().unwrap().bus
    }
    /// Every transaction since the last call, with its time in ms.
    pub fn take_ops() -> Vec<(i64, Op)> {
        core::mem::take(&mut STATE.lock().unwrap().ops)
    }
    /// Turns the transaction list off, for long runs that only need the panel memory.
    pub fn record(on: bool) {
        STATE.lock().unwrap().record = on;
    }
    /// Keeps a panel memory. `gap` is the offset that the driver adds to each window.
    pub fn attach_panel(width: usize, height: usize, gap: (usize, usize)) {
        let pixels = std::vec![0; width * height];
        let window = [0; 4];
        STATE.lock().unwrap().panel =
            Some(Panel { width, height, gap, pixels, window, draws: 0, on: false, asleep: false });
    }
    pub fn panel() -> Panel {
        STATE.lock().unwrap().panel.clone().expect("no panel attached")
    }
    /// Answers for [`Lcd::rx_param`]: command and the bytes to fill.
    pub fn on_read(read: impl FnMut(u8, &mut [u8]) + Send + 'static) {
        STATE.lock().unwrap().read = Some(Box::new(read));
    }
    pub fn set_completion(completion: Completion) {
        STATE.lock().unwrap().completion = completion;
    }
    /// Ends the transfer in progress.
    pub fn finish() {
        STATE.lock().unwrap().done = true;
        CHANGED.notify_all();
    }
    /// Makes the next `count` pixel transfers fail to start.
    pub fn fail_color(count: u32) {
        STATE.lock().unwrap().fail_color = count;
    }
}
