//! How long the output of the console waits for a USB host that takes nothing.
//!
//! A busy computer can pause for more than 50 ms. Output that is dropped then is lost for a program that waits for an
//! answer. But a port that nobody opened never takes anything, and must not hold up each new line.

/// Longest wait for a host that is there. It happens once: until the host reads again, later output is dropped at once.
const LIMIT_MS: u32 = 1000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Next {
    /// The port has room.
    Write,
    /// Look again in a few milliseconds.
    Wait,
    /// Nobody reads.
    Drop,
}

#[derive(Default)]
pub struct HostWait {
    /// When the port was first seen full.
    full_since: Option<u32>,
    gave_up: bool,
}
impl HostWait {
    pub const fn new() -> Self {
        Self { full_since: None, gave_up: false }
    }
    /// `room`: the host has taken the last packet. `host`: it sends start-of-frame packets.
    pub fn next(&mut self, now_ms: u32, room: bool, host: bool) -> Next {
        if room {
            *self = Self::new();
        }
        if !host {
            // Unplugged, or a charger. A host that comes back gets the whole time again.
            *self = Self::new();
            return Next::Drop;
        }
        if room {
            return Next::Write;
        }
        let since = *self.full_since.get_or_insert(now_ms);
        self.gave_up |= now_ms.wrapping_sub(since) >= LIMIT_MS;
        if self.gave_up { Next::Drop } else { Next::Wait }
    }
}
