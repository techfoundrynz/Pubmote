//! Keeps the newest connectivity log lines, for the `diagnostics` console command.
use core::ops::DerefMut;

/// Newest log lines in a fixed buffer. Records must end with a newline.
pub struct LogRing<B> {
    pub data: B,
    pub head: usize,
    pub length: usize,
    pub overwritten: u32,
}

impl<B: DerefMut<Target = [u8]>> LogRing<B> {
    pub const fn new(data: B) -> Self {
        LogRing { data, head: 0, length: 0, overwritten: 0 }
    }

    /// Removes whole old records until the new one fits.
    pub fn append(&mut self, record: &[u8]) {
        let capacity = self.data.len();
        if record.is_empty() || record.len() > capacity {
            return;
        }
        while capacity - self.length < record.len() {
            loop {
                let c = self.data[self.head];
                self.head = (self.head + 1) % capacity;
                self.length -= 1;
                if self.length == 0 || c == b'\n' {
                    break;
                }
            }
            self.overwritten += 1;
        }
        let tail = (self.head + self.length) % capacity;
        let (first, rest) = record.split_at(record.len().min(capacity - tail));
        self.data[tail..tail + first.len()].copy_from_slice(first);
        self.data[..rest.len()].copy_from_slice(rest);
        self.length += record.len();
    }

    pub fn clear(&mut self) {
        (self.head, self.length, self.overwritten) = (0, 0, 0);
    }

    /// Oldest first. `out` must hold `length` bytes.
    pub fn copy(&self, out: &mut [u8]) {
        let first = self.length.min(self.data.len() - self.head);
        out[..first].copy_from_slice(&self.data[self.head..self.head + first]);
        out[first..self.length].copy_from_slice(&self.data[..self.length - first]);
    }
}

const RECORD_CAPACITY: usize = 384;
const TRUNCATED: &[u8] = b" [truncated]";

/// Capture known connectivity tags only; settings/console logs may contain secrets.
const TAGS: [&[u8]; 10] = [
    b"PUBREMOTE-BLE-DRV:",
    b"PUBMOTE-WIFI:",
    b"PUBMOTE-OTA:",
    b"PUBREMOTE-UPDATE_SCREEN:",
    b"PUBREMOTE-CONNECTION:",
    b"PUBREMOTE-TRANSMITTER:",
    b"PUBREMOTE-RECEIVER:",
    b"PUBREMOTE-MEM:",
    b"PUBREMOTE-CHARGE_DRIVER_SY6970:",
    b"PUBREMOTE-POWERMANAGEMENT:",
];

fn capture_tag(line: &[u8]) -> bool {
    let Some(end) = line.iter().position(|b| *b == b')') else {
        return false;
    };
    let tag = line[end + 1..].trim_ascii_start();
    TAGS.iter().any(|known| tag.starts_with(known))
}

/// Removes colours and control characters and appends `\n`. Returns the length.
fn clean(line: &[u8], truncated: bool, record: &mut [u8; RECORD_CAPACITY]) -> usize {
    let mut length = 0;
    let mut i = 0;
    while i < line.len() && length < RECORD_CAPACITY - 2 {
        // Remove ANSI colours and keep every record on one line.
        if line[i] == 0x1b && line.get(i + 1) == Some(&b'[') {
            i += 2;
            while i < line.len() && !(b'@'..=b'~').contains(&line[i]) {
                i += 1;
            }
            i += 1;
            continue;
        }
        record[length] = match line[i] {
            b'\r' | b'\n' => b' ',
            b'\t' => b'\t',
            0..=0x1f => b'.',
            byte => byte,
        };
        length += 1;
        i += 1;
    }
    while length > 0 && record[length - 1] == b' ' {
        length -= 1;
    }
    if truncated {
        length = length.min(RECORD_CAPACITY - TRUNCATED.len() - 2);
        record[length..length + TRUNCATED.len()].copy_from_slice(TRUNCATED);
        length += TRUNCATED.len();
    }
    record[length] = b'\n';
    length + 1
}

/// One log line, ready for the ring.
pub struct Record {
    text: [u8; RECORD_CAPACITY],
    length: usize,
    truncated: bool,
}
impl Record {
    /// `None` for lines that must not be kept.
    pub fn new(line: &[u8]) -> Option<Record> {
        // The C version kept 383 characters of a line and called it truncated from
        // that length on.
        let kept = &line[..line.len().min(RECORD_CAPACITY - 1)];
        if !capture_tag(kept) {
            return None;
        }
        let mut record = Record { text: [0; RECORD_CAPACITY], length: 0, truncated: line.len() >= RECORD_CAPACITY - 1 };
        record.length = clean(kept, record.truncated, &mut record.text);
        Some(record)
    }
}

/// The kept lines and what was lost.
pub struct Capture<B> {
    pub ring: LogRing<B>,
    pub truncated: u32,
}
impl<B: DerefMut<Target = [u8]>> Capture<B> {
    pub const fn new(storage: B) -> Self {
        Capture { ring: LogRing::new(storage), truncated: 0 }
    }
    pub fn add(&mut self, record: &Record) {
        self.truncated += record.truncated as u32;
        self.ring.append(&record.text[..record.length]);
    }
    pub fn clear(&mut self) {
        self.ring.clear();
        self.truncated = 0;
    }
}
