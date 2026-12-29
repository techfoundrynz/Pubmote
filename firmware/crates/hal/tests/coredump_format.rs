//! The core dump image. `firmware/tests/tools/check_coredump.py` proves that Espressif's tools can read the
//! golden file.
use pm_hal::{
    EspErr, EspResult,
    coredump_format::{BLOCK, Dump, Registers, Task, check, size, stack_overflow, summary, write},
};

const PARTITION: u32 = 0x1_0000;
const GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/golden/base/coredump.bin");

/// Two stacks of internal RAM, one for each task.
struct Memory {
    base: u32,
    bytes: Vec<u8>,
}
impl Memory {
    fn new() -> Self {
        let mut memory = Memory { base: 0x3FCA_0000, bytes: vec![0; 0x2000] };
        for (n, b) in memory.bytes.iter_mut().enumerate() {
            *b = n as u8;
        }
        memory
    }
    fn set(&mut self, address: u32, value: u32) {
        let at = (address - self.base) as usize;
        self.bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    /// Saves the registers a0 and a1 of the caller below the stack pointer of a function.
    fn frame(&mut self, sp: u32, return_to: u32, caller_sp: u32) {
        self.set(sp - 16, return_to);
        self.set(sp - 12, caller_sp);
    }
    fn read(&self, address: u32, out: &mut [u8]) {
        let at = (address - self.base) as usize;
        out.copy_from_slice(&self.bytes[at..at + out.len()]);
    }
}

fn example() -> (Memory, Vec<Task<'static>>) {
    let mut memory = Memory::new();
    // The crashed task: three frames, then the end of the stack.
    memory.frame(0x3FCA_0E00, 0x8200_5678, 0x3FCA_0E40);
    memory.frame(0x3FCA_0E40, 0x8200_9ABC, 0x3FCA_0F00);
    memory.frame(0x3FCA_0F00, 0, 0x3FCA_0F80);
    // A waiting task with one caller.
    memory.frame(0x3FCA_1D00, 0x8200_4444, 0x3FCA_1E00);
    memory.frame(0x3FCA_1E00, 0, 0x3FCA_1F00);
    let mut a = core::array::from_fn(|n| 0x1000 + n as u32);
    (a[0], a[1]) = (0x8200_1234, 0x3FCA_0E00);
    let crashed = Registers {
        pc: 0x4200_1111,
        ps: 0x0006_0730,
        a,
        sar: 17,
        exccause: 28,
        excvaddr: 0x10,
        lbeg: 0x4005_6F5C,
        lend: 0x4005_6F72,
        lcount: 0,
    };
    (a[0], a[1]) = (0x8200_3333, 0x3FCA_1D00);
    let waiting = Registers { pc: 0x4037_8888, ps: 0x0006_0030, a, ..Registers::ZERO };
    let tasks = vec![
        Task { id: 0x3FCB_0000, name: "display", registers: crashed, stack_end: 0x3FCA_1000 },
        Task { id: 0x3FCB_0400, name: "IDLE0", registers: waiting, stack_end: 0x3FCA_2000 },
    ];
    (memory, tasks)
}
fn image(memory: &Memory, tasks: &[Task], limit: u32) -> EspResult<Vec<u8>> {
    let mut image = Vec::new();
    let dump = Dump {
        tasks,
        chip_revision: 2,
        elf_sha256: "0123456789",
        details: "LoadProhibited",
        special: &[(177, 0x4200_1111)],
        in_isr: false,
    };
    let len =
        write(&dump, limit, &mut |address, out| memory.read(address, out), &mut |offset, block: &[u8; BLOCK]| {
            assert_eq!(offset as usize, image.len());
            image.extend_from_slice(block);
            Ok(())
        })?;
    assert_eq!(len as usize, image.len());
    Ok(image)
}
fn reader(image: &[u8]) -> impl FnMut(u32, &mut [u8]) -> EspResult + '_ {
    |offset, out| {
        let mut bytes = image.iter().copied().chain(core::iter::repeat(0xFF)).skip(offset as usize);
        out.fill_with(|| bytes.next().unwrap());
        Ok(())
    }
}

#[test]
fn image_is_the_one_that_espressif_tools_read() {
    let (memory, tasks) = example();
    let image = image(&memory, &tasks, PARTITION).unwrap();
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(GOLDEN, &image).unwrap();
    }
    assert!(image == std::fs::read(GOLDEN).unwrap(), "the image differs from {GOLDEN}");
}
#[test]
fn summary_names_the_task_and_its_callers() {
    let (memory, tasks) = example();
    let image = image(&memory, &tasks, PARTITION).unwrap();
    check(PARTITION, &mut reader(&image)).unwrap();
    let summary = summary(PARTITION, &mut reader(&image)).unwrap();
    assert_eq!(summary.exc_task, "display");
    // Return addresses point behind the call, so the summary shows them minus 3.
    let expected = [0x4200_110E, 0x4200_1231, 0x4200_5675, 0x4200_9AB9];
    assert_eq!(summary.backtrace, expected, "{:x?}", summary.backtrace);
}
#[test]
fn damaged_and_empty_partitions_are_told_apart() {
    let (memory, tasks) = example();
    let good = image(&memory, &tasks, PARTITION).unwrap();
    assert_eq!(check(PARTITION, &mut reader(&[])), Err(EspErr::NOT_FOUND));
    assert_eq!(summary(PARTITION, &mut reader(&[])).unwrap_err(), EspErr::FAIL);

    let mut large = good.clone();
    large[..4].copy_from_slice(&(PARTITION + 1).to_le_bytes());
    assert_eq!(size(PARTITION, &mut reader(&large)), Err(EspErr::INVALID_SIZE));

    for at in [12, good.len() / 2, good.len() - 1] {
        let mut bad = good.clone();
        bad[at] ^= 1;
        assert_eq!(check(PARTITION, &mut reader(&bad)), Err(EspErr::INVALID_CRC), "byte {at}");
    }
}
#[test]
fn tasks_that_do_not_fit_are_left_out() {
    let (memory, tasks) = example();
    let all = image(&memory, &tasks, PARTITION).unwrap();
    let one = image(&memory, &tasks, all.len() as u32 - 1).unwrap();
    assert!(one.len() < all.len());
    check(PARTITION, &mut reader(&one)).unwrap();
    assert_eq!(summary(PARTITION, &mut reader(&one)).unwrap().exc_task, "display");
    assert_eq!(image(&memory, &tasks, 100).unwrap_err(), EspErr::NO_MEM);
}
/// The stack of the update thread is as large as the partition.
#[test]
fn a_stack_that_is_too_large_keeps_its_newest_part() {
    let (memory, tasks) = example();
    let one = image(&memory, &tasks[..1], PARTITION).unwrap();
    let limit = one.len() as u32 - 64;
    let short = image(&memory, &tasks, limit).unwrap();
    assert!(short.len() as u32 <= limit && short.len() as u32 > limit - 64);
    check(PARTITION, &mut reader(&short)).unwrap();
    let summary = summary(PARTITION, &mut reader(&short)).unwrap();
    assert_eq!(summary.exc_task, "display");
    assert_eq!(summary.backtrace[..3], [0x4200_110E, 0x4200_1231, 0x4200_5675]);
}
#[test]
fn a_stack_overflow_names_the_thread() {
    let message = "panicked at /home/x/.cargo/registry/src/index/esp-rtos-0.5.0/src/task/mod.rs:377:9:\n\
        Stack overflow detected in 0x3fcb1234. Stack pointer: 3c0f0010, Task stack range: 3c0f1000 ..= 3c0f9000";
    assert_eq!(stack_overflow(message), Some((0x3FCB_1234, 0x3C0F_0010)));
    for other in
        ["", "panicked at a.rs:1:2:\nno", "Stack overflow detected in 0x3fcb1234", "Stack overflow detected in x"]
    {
        assert_eq!(stack_overflow(other), None, "{other}");
    }
}
