//! `esp_log`: ESP-IDF's line format, a level for each tag and a replaceable output.
use super::sync::Critical;
use crate::{ConsolePort as Port, line_ring::LineRing};
use alloc::{boxed::Box, vec::Vec};
use core::{
    ffi::CStr,
    fmt::{self, Write},
    sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use embassy_time::Timer;
use esp_hal::peripherals::{UART0, USB_DEVICE};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Level {
    None = 0,
    Error,
    Warn,
    Info,
    Debug,
    Verbose,
}
/// Gets one complete line, with color codes and the line feed.
pub type Output = fn(&[u8]);

struct Levels {
    default: Level,
    tags: [Option<(&'static CStr, Level)>; 24],
}
static LEVELS: Critical<Levels> = Critical::new(Levels { default: Level::Info, tags: [None; 24] });
static OUTPUT: Critical<Output> = Critical::new(sink);
static PORT: Critical<Port> = Critical::new(Port::UsbSerialJtag);

/// After a crash, lines go straight to the port and no lock is taken.
static CRASHED: AtomicBool = AtomicBool::new(false);

pub fn enabled(level: Level, tag: &CStr) -> bool {
    if CRASHED.load(Relaxed) {
        return level <= Level::Info;
    }
    LEVELS.with(|l| {
        let own = l.tags.iter().flatten().find(|(t, _)| *t == tag);
        level <= own.map_or(l.default, |(_, level)| *level)
    })
}
/// `tag` "*" sets the default level and forgets all others, as in ESP-IDF.
pub fn set_level(tag: &CStr, level: Level) {
    if tag == c"*" {
        LEVELS.with(|l| *l = Levels { default: level, tags: [None; 24] });
        return;
    }
    let known = LEVELS.with(|l| {
        let own = l.tags.iter_mut().flatten().find(|(t, _)| *t == tag);
        own.map(|entry| entry.1 = level).is_some()
    });
    if !known {
        // The copy is never freed. There is one for each tag that gets its own level.
        let name: &'static CStr = Box::leak(tag.into());
        LEVELS.with(|l| {
            if let Some(free) = l.tags.iter_mut().find(|t| t.is_none()) {
                *free = Some((name, level));
            }
        });
    }
}
/// Replaces the function that gets the finished lines, and returns the previous one.
pub fn set_output(new: Output) -> Output {
    OUTPUT.with(|o| core::mem::replace(o, new))
}
pub(super) fn set_port(port: Port) {
    PORT.set(port);
}

/// A line that starts on the stack and moves to the heap if it gets long. It is cut when there is
/// no memory, so logging never fails.
struct Line {
    short: [u8; 128],
    len: usize,
    long: Vec<u8>,
}
impl Line {
    fn new() -> Self {
        Line { short: [0; 128], len: 0, long: Vec::new() }
    }
    fn bytes(&self) -> &[u8] {
        if self.long.is_empty() { &self.short[..self.len] } else { &self.long }
    }
}
impl Write for Line {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let s = s.as_bytes();
        if self.long.is_empty() {
            if let Some(space) = self.short.get_mut(self.len..self.len + s.len()) {
                space.copy_from_slice(s);
                self.len += s.len();
                return Ok(());
            }
            self.long.try_reserve(self.len + s.len() + 64).map_err(|_| fmt::Error)?;
            self.long.extend_from_slice(&self.short[..self.len]);
        }
        self.long.try_reserve(s.len()).map_err(|_| fmt::Error)?;
        self.long.extend_from_slice(s);
        Ok(())
    }
}
fn emit(line: &Line) {
    if CRASHED.load(Relaxed) {
        write_polling(line.bytes());
    } else if super::task::in_isr() {
        sink(line.bytes());
    } else {
        OUTPUT.get()(line.bytes());
    }
}
pub fn write(level: Level, tag: &CStr, args: fmt::Arguments) {
    let (letter, color) = match level {
        Level::None => return,
        Level::Error => ('E', "\x1b[0;31m"),
        Level::Warn => ('W', "\x1b[0;33m"),
        Level::Info => ('I', "\x1b[0;32m"),
        Level::Debug => ('D', ""),
        Level::Verbose => ('V', ""),
    };
    let mut line = Line::new();
    let tag = tag.to_str().unwrap_or("?");
    let _ = write!(line, "{color}{letter} ({}) {tag}: {args}\x1b[0m\n", super::time::now_ms() as u32);
    emit(&line);
}
/// Plain console output, without a log prefix.
pub fn print(args: fmt::Arguments) {
    let mut line = Line::new();
    let _ = writeln!(line, "{args}");
    emit(&line);
}

/// Room for the output of a slow console. In PSRAM, because it is large.
const RING_SIZE: usize = 16 * 1024;
static RING: Critical<Option<LineRing>> = Critical::new(None);
static LINES: Signal<CriticalSectionRawMutex, ()> = Signal::new();

/// The default output. Never waits once [`writer`] runs. Before that it writes to the port directly.
fn sink(line: &[u8]) {
    let queued = RING.with(|ring| ring.as_mut().map(|ring| ring.push(line)).is_some());
    if queued {
        LINES.signal(());
    } else {
        write_polling(line);
    }
}
/// Writes the queued lines to the console. Run it once, on the `System` executor.
pub async fn writer() -> ! {
    if let Some(ring) = LineRing::new(RING_SIZE) {
        RING.with(|r| *r = Some(ring));
    }
    let port = PORT.get();
    let mut last_ok = super::time::now_us();
    loop {
        LINES.wait().await;
        loop {
            let mut part = [0; 64];
            let (len, dropped) = RING.with(|r| {
                let Some(ring) = r else { return (0, 0) };
                (ring.take(&mut part), ring.take_dropped())
            });
            for &byte in &part[..len] {
                if byte == b'\n' {
                    put(port, b'\r', &mut last_ok).await;
                }
                put(port, byte, &mut last_ok).await;
            }
            finish(port);
            if dropped > 0 {
                crate::logw!(c"log", "{dropped} lines lost");
            } else if len == 0 {
                break;
            }
        }
    }
}
async fn put(port: Port, byte: u8, last_ok: &mut i64) {
    while !try_put(port, byte) {
        finish(port);
        if gave_up(port, *last_ok) {
            return;
        }
        // The FIFO of the UART takes 11 ms to empty.
        Timer::after_millis(if port == Port::Uart0 { 5 } else { 1 }).await;
    }
    *last_ok = super::time::now_us();
}
/// Writes the queued lines now, and waits for the port. For a restart and before deep sleep.
pub fn flush() {
    let mut part = [0; 64];
    loop {
        let len = RING.with(|r| r.as_mut().map_or(0, |ring| ring.take(&mut part)));
        if len == 0 {
            return;
        }
        write_polling(&part[..len]);
    }
}
/// [`flush`] for the panic handler. The crash may have happened while the queue was locked.
pub(super) fn flush_after_crash() {
    CRASHED.store(true, Relaxed);
    let mut part = [0; 64];
    // SAFETY: only this core still runs, and it never goes back to the code that may hold the lock.
    while let Some(ring) = unsafe { RING.after_crash() } {
        let len = ring.take(&mut part);
        if len == 0 {
            return;
        }
        write_polling(&part[..len]);
    }
}

/// Writes to the port directly, and waits for it. For early boot and the panic handler. Drops output
/// when no USB host reads it for 50 ms, as the ESP-IDF console does.
pub fn write_polling(bytes: &[u8]) {
    static LAST_OK: AtomicU32 = AtomicU32::new(0);
    // SAFETY: a plain value, and only its age matters.
    let port = unsafe { *PORT.after_crash() };
    let put = |byte| {
        while !try_put(port, byte) {
            finish(port);
            let now = super::time::now_ms() as u32;
            if port == Port::UsbSerialJtag && now.wrapping_sub(LAST_OK.load(Relaxed)) > 50 {
                return;
            }
        }
        LAST_OK.store(super::time::now_ms() as u32, Relaxed);
    };
    for &byte in bytes {
        if byte == b'\n' {
            put(b'\r');
        }
        put(byte);
    }
    finish(port);
}
fn gave_up(port: Port, last_ok: i64) -> bool {
    port == Port::UsbSerialJtag && super::time::now_us() - last_ok > 50_000
}
/// False when the port has no room now.
fn try_put(port: Port, byte: u8) -> bool {
    match port {
        Port::Uart0 => {
            let uart = UART0::regs();
            let room = uart.status().read().txfifo_cnt().bits() < 126;
            if room {
                // SAFETY: any byte is a valid FIFO entry.
                uart.fifo().write(|w| unsafe { w.rxfifo_rd_byte().bits(byte) });
            }
            room
        }
        Port::UsbSerialJtag => {
            let usb = USB_DEVICE::regs();
            let room = usb.ep1_conf().read().serial_in_ep_data_free().bit();
            if room {
                // SAFETY: any byte is a valid FIFO entry.
                usb.ep1().write(|w| unsafe { w.rdwr_byte().bits(byte) });
            }
            room
        }
    }
}
/// Sends a USB packet that is not full.
fn finish(port: Port) {
    if port == Port::UsbSerialJtag {
        USB_DEVICE::regs().ep1_conf().modify(|_, w| w.wr_done().set_bit());
    }
}
