//! `esp_log`: ESP-IDF's line format, a level for each tag and a replaceable output.
use super::sync::Critical;
use alloc::{boxed::Box, vec::Vec};
use core::{
    ffi::CStr,
    fmt::{self, Write},
};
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

/// Which port carries the log.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Port {
    UsbSerialJtag,
    /// 115200 baud, set up by the ROM.
    Uart0,
}

struct Levels {
    default: Level,
    tags: [Option<(&'static CStr, Level)>; 24],
}
static LEVELS: Critical<Levels> = Critical::new(Levels { default: Level::Info, tags: [None; 24] });
static OUTPUT: Critical<Output> = Critical::new(write_polling);
static PORT: Critical<Port> = Critical::new(Port::UsbSerialJtag);

pub fn enabled(level: Level, tag: &CStr) -> bool {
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
    if super::task::in_isr() {
        write_polling(line.bytes());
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

/// Writes to the port without a lock, for interrupts, early boot and the panic handler. Drops
/// output when no USB host reads it for 50 ms, as the ESP-IDF console does.
#[esp_hal::ram]
pub fn write_polling(bytes: &[u8]) {
    let port = PORT.get();
    for &byte in bytes {
        if byte == b'\n' {
            put(port, b'\r');
        }
        put(port, byte);
    }
    if port == Port::UsbSerialJtag {
        USB_DEVICE::regs().ep1_conf().modify(|_, w| w.wr_done().set_bit());
    }
}
#[esp_hal::ram]
fn put(port: Port, byte: u8) {
    static LAST_OK: Critical<i64> = Critical::new(0);
    match port {
        Port::Uart0 => {
            let uart = UART0::regs();
            while uart.status().read().txfifo_cnt().bits() >= 126 {}
            // SAFETY: any byte is a valid FIFO entry.
            uart.fifo().write(|w| unsafe { w.rxfifo_rd_byte().bits(byte) });
        }
        Port::UsbSerialJtag => {
            let usb = USB_DEVICE::regs();
            while usb.ep1_conf().read().serial_in_ep_data_free().bit_is_clear() {
                if super::time::now_us() - LAST_OK.get() > 50_000 {
                    return;
                }
                usb.ep1_conf().modify(|_, w| w.wr_done().set_bit());
            }
            // SAFETY: any byte is a valid FIFO entry.
            usb.ep1().write(|w| unsafe { w.rdwr_byte().bits(byte) });
            LAST_OK.set(super::time::now_us());
        }
    }
}
