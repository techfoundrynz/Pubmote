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
