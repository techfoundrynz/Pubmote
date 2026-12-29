//! The log: ESP-IDF's line format, a level for each tag and a replaceable output.
use super::{console, sync::Critical};
use crate::line_ring::LineRing;
use alloc::{boxed::Box, vec::Vec};
use core::{
    ffi::CStr,
    fmt::{self, Write},
    sync::atomic::{AtomicBool, Ordering::Relaxed},
};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use embassy_time::Timer;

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
        console::write_polling(line.bytes());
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
    let _ = writeln!(line, "{color}{letter} ({}) {tag}: {args}\x1b[0m", super::time::now_ms() as u32);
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
struct Queue {
    ring: LineRing,
    /// Counters of bytes since boot.
    queued: u32,
    written: u32,
}
static QUEUE: Critical<Option<Queue>> = Critical::new(None);
static LINES: Signal<CriticalSectionRawMutex, ()> = Signal::new();

/// The default output. Never waits once [`writer`] runs. Before that it writes to the port directly.
fn sink(line: &[u8]) {
    let queued = QUEUE.with(|queue| {
        let Some(queue) = queue else { return false };
        if queue.ring.push(line) {
            queue.queued = queue.queued.wrapping_add(line.len() as u32);
        }
        true
    });
    if queued {
        LINES.signal(());
    } else {
        console::write_polling(line);
    }
}
/// Writes the queued lines to the console. Run it once, on the `System` executor.
pub async fn writer() -> ! {
    if let Some(ring) = LineRing::new(RING_SIZE) {
        QUEUE.with(|q| *q = Some(Queue { ring, queued: 0, written: 0 }));
    }
    let mut part = [0; 128];
    loop {
        LINES.wait().await;
        while let Some((len, dropped)) = QUEUE.with(|q| {
            let queue = q.as_mut()?;
            Some((queue.ring.take_line(&mut part), queue.ring.take_dropped())).filter(|taken| *taken != (0, 0))
        }) {
            // Other output waits until the line is complete.
            let mut out = console::lock().await;
            let mut len = len;
            loop {
                out.write(&part[..len]).await;
                let line_ended = len == 0 || part[len - 1] == b'\n';
                len = QUEUE.with(|q| {
                    let Some(queue) = q else { return 0 };
                    queue.written = queue.written.wrapping_add(len as u32);
                    if line_ended { 0 } else { queue.ring.take_line(&mut part) }
                });
                if len == 0 {
                    break;
                }
            }
            drop(out);
            if dropped > 0 {
                crate::logw!(c"log", "{dropped} lines lost");
            }
        }
    }
}
/// Waits until the lines queued before the call are written, but at most 100 ms.
pub async fn flush() {
    let Some(target) = QUEUE.with(|q| q.as_ref().map(|q| q.queued)) else { return };
    for _ in 0..50 {
        if QUEUE.with(|q| q.as_ref().is_none_or(|q| q.written.wrapping_sub(target) as i32 >= 0)) {
            return;
        }
        Timer::after_millis(2).await;
    }
}
/// Writes the queued lines now, and waits for the port. For a restart and before deep sleep.
pub(super) fn flush_polling() {
    let mut part = [0; 64];
    loop {
        let len = QUEUE.with(|q| q.as_mut().map_or(0, |queue| queue.ring.take(&mut part)));
        if len == 0 {
            return console::wait_until_sent();
        }
        console::write_polling(&part[..len]);
    }
}
/// [`flush_polling`] for the panic handler. The crash may have happened while the queue was locked.
pub(super) fn flush_after_crash() {
    CRASHED.store(true, Relaxed);
    let mut part = [0; 64];
    // SAFETY: only this core still runs, and it never goes back to the code that may hold the lock.
    while let Some(queue) = unsafe { QUEUE.after_crash() } {
        let len = queue.ring.take(&mut part);
        if len == 0 {
            return;
        }
        console::write_polling(&part[..len]);
    }
}
