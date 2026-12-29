//! The core dump image of ESP-IDF 6.1: an ELF core file with a 12-byte header and a SHA-256.
//! `esp-coredump` and GDB read it, and so does firmware up to 0.12. No hardware access here.
use crate::{CoredumpSummary, EspErr, EspResult};
use alloc::{string::String, vec::Vec};
use core::iter::once;
use sha2::{Digest, Sha256};

/// ESP32-S3, ELF format 1.4 with SHA-256.
const VERSION: u32 = 9 << 16 | 1 << 8 | 4;
const HEADER: u32 = 12;
const CHECKSUM: u32 = 32;
/// Data is written in blocks of this size.
pub const BLOCK: usize = 32;
const ELF_HEADER: u32 = 52;
const SEGMENT_HEADER: u32 = 32;
const PT_LOAD: u32 = 1;
const PT_NOTE: u32 = 4;
const NOTE_REGISTERS: u32 = 1;
const NOTE_INFO: u32 = 8266;
const NOTE_EXTRA: u32 = 677;
const NOTE_DETAILS: u32 = 679;
/// Marks the frame of the crashed task.
const CRASHED: u32 = 0xDEAD_BEEF;
/// Size of the FreeRTOS exception frame in front of each saved stack.
const FRAME: u32 = 112;
/// A stand-in for the FreeRTOS task control block. The name is where FreeRTOS keeps it.
const TCB: u32 = 96;
const TCB_NAME: usize = 52;
const TCB_NAME_LEN: usize = 16;
const PC_INVALID_FETCH: u32 = 20;

/// CPU registers of a stopped task. `a` are the 16 registers of its window.
#[derive(Clone, Copy, Default, Debug)]
pub struct Registers {
    pub pc: u32,
    pub ps: u32,
    pub a: [u32; 16],
    pub sar: u32,
    pub exccause: u32,
    pub excvaddr: u32,
    pub lbeg: u32,
    pub lend: u32,
    pub lcount: u32,
}
impl Registers {
    pub const ZERO: Registers =
        Registers { pc: 0, ps: 0, a: [0; 16], sar: 0, exccause: 0, excvaddr: 0, lbeg: 0, lend: 0, lcount: 0 };
}
#[derive(Clone, Copy)]
pub struct Task<'a> {
    /// Address that names the task in the dump. Different for each task.
    pub id: u32,
    pub name: &'a str,
    pub registers: Registers,
    /// End of the stack. The dump has everything from the stack pointer up to here.
    pub stack_end: u32,
}
impl Task<'_> {
    /// Where the saved stack starts: below the stack pointer are 16 to 32 bytes that belong to
    /// the frame, then comes the exception frame.
    fn stack_start(&self) -> u32 {
        (self.registers.a[1] & !15).wrapping_sub(32)
    }
    fn stack_len(&self) -> u32 {
        self.stack_end.saturating_sub(self.stack_start()) & !3
    }
    fn load_len(&self) -> u32 {
        FRAME + self.stack_len()
    }
    /// The layout of FreeRTOS' `XtExcFrame`.
    fn frame(&self, crashed: bool) -> [u32; FRAME as usize / 4] {
        let r = &self.registers;
        let mut frame = [0; FRAME as usize / 4];
        frame[0] = if crashed { CRASHED } else { 1 };
        frame[1] = r.pc;
        frame[2] = r.ps;
        frame[3..19].copy_from_slice(&r.a);
        frame[19..25].copy_from_slice(&[r.sar, r.exccause, r.excvaddr, r.lbeg, r.lend, r.lcount]);
        frame
    }
}
pub struct Dump<'a> {
    /// The crashed task comes first.
    pub tasks: &'a [Task<'a>],
    pub chip_revision: u32,
    /// Start of the SHA-256 of the program's ELF file, as hex digits.
    pub elf_sha256: &'a str,
    /// Why it crashed. Empty if there is nothing to tell.
    pub details: &'a str,
    /// Exception registers of the CPU: number and value.
    pub special: &'a [(u32, u32)],
    pub in_isr: bool,
}

/// Collects bytes into blocks and hashes them.
struct Output<'a> {
    block: [u8; BLOCK],
    len: usize,
    offset: u32,
    hash: Sha256,
    write: &'a mut dyn FnMut(u32, &[u8; BLOCK]) -> EspResult,
    result: EspResult,
}
impl Output<'_> {
    fn bytes(&mut self, mut data: &[u8]) {
        while !data.is_empty() {
            let part = data.len().min(BLOCK - self.len);
            self.block[self.len..self.len + part].copy_from_slice(&data[..part]);
            self.len += part;
            data = &data[part..];
            if self.len == BLOCK {
                self.hash.update(self.block);
                self.flush();
            }
        }
    }
    fn flush(&mut self) {
        if self.result.is_ok() {
            self.result = (self.write)(self.offset, &self.block);
        }
        self.offset += BLOCK as u32;
        self.len = 0;
        self.block = [0; BLOCK];
    }
    fn words(&mut self, words: &[u32]) {
        for word in words {
            self.bytes(&word.to_le_bytes());
        }
    }
    /// Zeros up to a multiple of `align`.
    fn pad(&mut self, align: usize) {
        let position = self.offset as usize + self.len;
        for _ in position..position.next_multiple_of(align) {
            self.bytes(&[0]);
        }
    }
    fn note(&mut self, name: &str, kind: u32, len: u32) {
        self.words(&[name.len() as u32 + 1, len, kind]);
        self.bytes(name.as_bytes());
        self.bytes(&[0]);
        self.pad(4);
    }
}
fn note_len(name: &str, len: u32) -> u32 {
    12 + (name.len() as u32 + 1).next_multiple_of(4) + len.next_multiple_of(4)
}
/// Process status, 128 register slots and one spare word.
const REGISTER_NOTE: u32 = 72 + 128 * 4 + 4;
const INFO_NOTE: u32 = 72;
const EXTRA_NOTE: u32 = 4 + 2 * 8 + 16 * 8 + 4;

fn image_len(dump: &Dump, first: &Task, others: usize) -> u32 {
    let others = &dump.tasks[1..=others];
    let segments = 2 + 2 * (1 + others.len()) as u32;
    let data: u32 = once(first).chain(others).map(|t| note_len("CORE", REGISTER_NOTE) + TCB + t.load_len()).sum();
    let elf = ELF_HEADER + segments * SEGMENT_HEADER + data + end_notes_len(dump);
    (HEADER + elf).next_multiple_of(BLOCK as u32) + CHECKSUM
}
fn end_notes_len(dump: &Dump) -> u32 {
    let mut len = note_len("ESP_CORE_DUMP_INFO", INFO_NOTE) + note_len("ESP_EXTRA_INFO", EXTRA_NOTE);
    if !dump.details.is_empty() {
        len += note_len("ESP_PANIC_DETAILS", dump.details.len() as u32);
    }
    len
}

/// Writes the image in order, in blocks, and returns its size. `read` copies device memory.
/// Tasks at the end are left out if the image would be larger than `limit`. If the first one alone is too large, the
/// oldest part of its stack is left out.
pub fn write(
    dump: &Dump,
    limit: u32,
    read: &mut dyn FnMut(u32, &mut [u8]),
    write: &mut dyn FnMut(u32, &[u8; BLOCK]) -> EspResult,
) -> EspResult<u32> {
    let mut first = *dump.tasks.first().ok_or(EspErr::INVALID_ARG)?;
    let mut others = dump.tasks.len() - 1;
    while others > 0 && image_len(dump, &first, others) > limit {
        others -= 1;
    }
    let excess = image_len(dump, &first, others).saturating_sub(limit).next_multiple_of(BLOCK as u32);
    if excess > first.stack_len() {
        return Err(EspErr::NO_MEM);
    }
    first.stack_end -= excess;
    let total = image_len(dump, &first, others);
    let count = 1 + others;
    let tasks = || once(&first).chain(&dump.tasks[1..count]);
    let mut out = Output { block: [0; BLOCK], len: 0, offset: 0, hash: Sha256::new(), write, result: Ok(()) };
    out.words(&[total, VERSION, dump.chip_revision]);

    // ELF header: 32 bit, little endian, core file, Xtensa.
    let segments = 2 + 2 * count as u32;
    out.bytes(&[0x7F, b'E', b'L', b'F', 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    out.words(&[4 | 0x5E << 16, 1, 0, ELF_HEADER, 0, 0]);
    out.words(&[ELF_HEADER | SEGMENT_HEADER << 16, segments | 40 << 16, 0]);

    // Program headers, in the order of the data.
    let mut offset = ELF_HEADER + segments * SEGMENT_HEADER;
    let mut segment = |out: &mut Output, kind: u32, address: u32, len: u32| {
        out.words(&[kind, offset, address, address, len, len, 6, 0]);
        offset += len;
    };
    segment(&mut out, PT_NOTE, 0, count as u32 * note_len("CORE", REGISTER_NOTE));
    for task in tasks() {
        segment(&mut out, PT_LOAD, task.id, TCB);
        segment(&mut out, PT_LOAD, task.stack_start().wrapping_sub(FRAME), task.load_len());
    }
    segment(&mut out, PT_NOTE, 0, end_notes_len(dump));

    for task in tasks() {
        let r = &task.registers;
        out.note("CORE", NOTE_REGISTERS, REGISTER_NOTE);
        let mut status = [0; 18];
        status[6] = task.id; // The process number.
        out.words(&status);
        // GDB cannot unwind a frame with PS.EXCM set.
        let ps = if r.ps & 0x20 != 0 { r.ps & !0x10 } else { r.ps };
        // Window base 0 with only one window in use: the older ones are on the stack.
        out.words(&[r.pc, ps, r.lbeg, r.lend, r.lcount, r.sar, 1, 0]);
        out.words(&[0; 56]);
        out.words(&r.a);
        out.words(&[0; 48 + 1]);
    }
    for (index, task) in tasks().enumerate() {
        let mut tcb = [0; TCB as usize];
        let start = task.stack_start().wrapping_sub(FRAME);
        tcb[..4].copy_from_slice(&start.to_le_bytes());
        for (to, from) in tcb[TCB_NAME..TCB_NAME + TCB_NAME_LEN - 1].iter_mut().zip(task.name.bytes()) {
            *to = from;
        }
        out.bytes(&tcb);
        out.words(&task.frame(index == 0));
        let mut address = task.stack_start();
        let mut left = task.stack_len();
        while left > 0 {
            let mut part = [0; 64];
            let part = &mut part[..left.min(64) as usize];
            read(address, part);
            out.bytes(part);
            address += part.len() as u32;
            left -= part.len() as u32;
        }
    }

    out.note("ESP_CORE_DUMP_INFO", NOTE_INFO, INFO_NOTE);
    let mut sha = [0; INFO_NOTE as usize - 4];
    for (to, from) in sha[..64].iter_mut().zip(dump.elf_sha256.bytes()) {
        *to = from;
    }
    out.words(&[VERSION]);
    out.bytes(&sha);
    out.note("ESP_EXTRA_INFO", NOTE_EXTRA, EXTRA_NOTE);
    out.words(&[first.id, 232, first.registers.exccause, 238, first.registers.excvaddr]);
    for index in 0..16 {
        let (number, value) = dump.special.get(index).copied().unwrap_or((0, 0));
        out.words(&[number, value]);
    }
    out.words(&[dump.in_isr as u32]);
    if !dump.details.is_empty() {
        out.note("ESP_PANIC_DETAILS", NOTE_DETAILS, dump.details.len() as u32);
        out.bytes(dump.details.as_bytes());
        out.pad(4);
    }

    out.pad(BLOCK);
    let checksum: [u8; 32] = out.hash.clone().finalize().into();
    out.block = checksum;
    out.flush();
    out.result.map(|()| total)
}

/// Reads part of the image, from its start.
pub type Read<'a> = &'a mut dyn FnMut(u32, &mut [u8]) -> EspResult;
fn word(read: Read, offset: u32) -> EspResult<u32> {
    let mut bytes = [0; 4];
    read(offset, &mut bytes)?;
    Ok(u32::from_le_bytes(bytes))
}

/// Size of the stored image. `NOT_FOUND` for an empty partition, `INVALID_SIZE` for an impossible
/// size.
pub fn size(partition: u32, read: Read) -> EspResult<u32> {
    match word(read, 0)? {
        u32::MAX => Err(EspErr::NOT_FOUND),
        size if size < 4 || size > partition => Err(EspErr::INVALID_SIZE),
        size => Ok(size),
    }
}
/// Compares the checksum. `INVALID_CRC` if it is wrong.
pub fn check(partition: u32, read: Read) -> EspResult {
    let size = size(partition, read)?;
    // A size below the checksum is not possible in a real image.
    let end = size.checked_sub(CHECKSUM).ok_or(EspErr::INVALID_CRC)?;
    let mut hash = Sha256::new();
    let mut offset = 0;
    while offset < end {
        let mut block = [0; 256];
        let block = &mut block[..(end - offset).min(256) as usize];
        read(offset, block)?;
        hash.update(&*block);
        offset += block.len() as u32;
    }
    let mut stored = [0; 32];
    read(end, &mut stored)?;
    let expected: [u8; 32] = hash.finalize().into();
    if stored == expected { Ok(()) } else { Err(EspErr::INVALID_CRC) }
}

/// The scheduler checks at each switch whether the stack pointer of a thread left its stack, and panics if so. That
/// happens long after the calls that were too deep, and the message has only addresses. This gets them: the
/// thread, and its saved registers.
pub fn stack_overflow(message: &str) -> Option<(u32, u32)> {
    let hex = |after: &str| {
        let text = message.split_once(after)?.1.trim_start_matches("0x");
        let end = text.find(|c: char| !c.is_ascii_hexdigit()).unwrap_or(text.len());
        u32::from_str_radix(&text[..end], 16).ok()
    };
    Some((hex("Stack overflow detected in ")?, hex("Stack pointer: ")?))
}

/// Code address of a stack frame: the return address has the window size in its high bits, and it
/// points behind the call.
pub fn code_address(pc: u32) -> u32 {
    let pc = if pc & 0x8000_0000 != 0 { pc & 0x3FFF_FFFF | 0x4000_0000 } else { pc };
    pc.wrapping_sub(3)
}
pub fn is_code(address: u32) -> bool {
    (0x4000_0000..0x4006_0000).contains(&address) // ROM
        || (0x4037_0000..0x403E_0000).contains(&address) // Internal RAM
        || (0x4200_0000..0x4400_0000).contains(&address) // Flash and PSRAM
        || (0x600F_E000..0x6010_0000).contains(&address) // RTC RAM
}
/// Internal RAM or the window of flash and PSRAM.
pub fn is_memory(address: u32) -> bool {
    (0x3FC8_8000..0x3FD0_0000).contains(&address) || (0x3C00_0000..0x3E00_0000).contains(&address)
}
pub fn is_stack(address: u32) -> bool {
    is_memory(address) && address & 15 == 0
}
/// Walks the frames of a windowed stack, whose registers were all saved to memory. Calls `frame`
/// with the code address and the stack pointer of each. Returns false if the stack is damaged.
pub fn backtrace(
    registers: (u32, u32, u32),
    invalid_fetch: bool,
    depth: usize,
    read: &mut dyn FnMut(u32) -> Option<u32>,
    frame: &mut dyn FnMut(u32, u32),
) -> bool {
    let (mut pc, mut sp, mut next) = registers;
    // After a jump to a wrong address, the first program counter is that address.
    let mut good = is_stack(sp) && (is_code(code_address(pc)) || invalid_fetch);
    frame(code_address(pc), sp);
    for _ in 1..depth {
        if next == 0 || !good {
            break;
        }
        let saved = read(sp.wrapping_sub(16)).zip(read(sp.wrapping_sub(12)));
        let Some((a0, a1)) = saved else { return false };
        (pc, next, sp) = (next, a0, a1);
        good = is_stack(sp) && is_code(code_address(pc));
        if good {
            frame(code_address(pc), sp);
        }
    }
    good
}

/// The short form of a dump for the console, also of one from firmware up to 0.12. The backtrace has at most
/// 16 code addresses, the crash first.
pub fn summary(partition: u32, read: Read) -> EspResult<CoredumpSummary> {
    check(partition, read).map_err(|_| EspErr::FAIL)?;
    let mut summary = CoredumpSummary::default();
    let elf = HEADER;
    let headers = elf + word(read, elf + 28)?;
    let count = word(read, elf + 44)? & 0xFFFF;
    let mut segments = Vec::new();
    for index in 0..count.min(256) {
        let at = headers + index * SEGMENT_HEADER;
        segments.push((word(read, at)?, elf + word(read, at + 4)?, word(read, at + 8)?, word(read, at + 16)?));
    }
    let mut crashed = None;
    for &(_, start, _, len) in segments.iter().filter(|s| s.0 == PT_NOTE) {
        let mut at = start;
        while at < start.saturating_add(len) {
            let data = at + 12 + word(read, at)?.next_multiple_of(4);
            if word(read, at + 8)? == NOTE_EXTRA {
                crashed = Some(word(read, data)?);
            }
            at = data + word(read, at + 4)?.next_multiple_of(4);
        }
    }
    let mut loads = segments.iter().filter(|s| s.0 == PT_LOAD);
    // The stack follows the task control block.
    let Some(tcb) = loads.by_ref().find(|s| Some(s.2) == crashed) else { return Ok(summary) };
    let mut name = [0; TCB_NAME_LEN];
    read(tcb.1 + TCB_NAME as u32, &mut name)?;
    let end = name.iter().position(|b| *b == 0).unwrap_or(TCB_NAME_LEN);
    summary.exc_task = String::from_utf8_lossy(&name[..end]).into_owned();
    let Some(&(_, stack, address, len)) = loads.next() else { return Ok(summary) };
    let registers = (word(read, stack + 4)?, word(read, stack + 16)?, word(read, stack + 12)?);
    let invalid_fetch = word(read, stack + 80)? == PC_INVALID_FETCH;
    let mut in_stack = |at: u32| {
        let offset = at.checked_sub(address).filter(|o| o.saturating_add(4) <= len)?;
        word(read, stack + offset).ok()
    };
    backtrace(registers, invalid_fetch, 16, &mut in_stack, &mut |pc, _| summary.backtrace.push(pc));
    Ok(summary)
}
