//! Finished log lines on their way to the console. Adding a line never waits: if there is no room for the
//! whole line, it is dropped and counted.
use alloc::vec::Vec;

pub struct LineRing {
    buffer: Vec<u8>,
    start: usize,
    len: usize,
    dropped: u32,
}
impl LineRing {
    /// `None` when out of memory.
    pub fn new(size: usize) -> Option<Self> {
        let mut buffer = Vec::new();
        buffer.try_reserve_exact(size).ok()?;
        buffer.resize(size, 0);
        Some(Self::with_buffer(buffer))
    }
    pub fn with_buffer(buffer: Vec<u8>) -> Self {
        LineRing { buffer, start: 0, len: 0, dropped: 0 }
    }
    pub fn push(&mut self, line: &[u8]) -> bool {
        let size = self.buffer.len();
        if line.len() > size - self.len {
            self.dropped = self.dropped.saturating_add(1);
            return false;
        }
        let end = (self.start + self.len) % size;
        let first = line.len().min(size - end);
        self.buffer[end..end + first].copy_from_slice(&line[..first]);
        self.buffer[..line.len() - first].copy_from_slice(&line[first..]);
        self.len += line.len();
        true
    }
    /// Moves the oldest bytes to `out` and returns how many.
    pub fn take(&mut self, out: &mut [u8]) -> usize {
        let count = self.len.min(out.len());
        let first = count.min(self.buffer.len() - self.start);
        out[..first].copy_from_slice(&self.buffer[self.start..self.start + first]);
        out[first..count].copy_from_slice(&self.buffer[..count - first]);
        self.start = (self.start + count) % self.buffer.len().max(1);
        self.len -= count;
        count
    }
    /// [`take`](Self::take), but nothing after the first line feed.
    pub fn take_line(&mut self, out: &mut [u8]) -> usize {
        let count = self.len.min(out.len());
        let queued = |n| self.buffer[(self.start + n) % self.buffer.len()];
        let end = (0..count).find(|n| queued(*n) == b'\n').map_or(count, |n| n + 1);
        self.take(&mut out[..end])
    }
    /// How many lines were dropped since the last call.
    pub fn take_dropped(&mut self) -> u32 {
        core::mem::take(&mut self.dropped)
    }
}
