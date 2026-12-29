//! Machine words for the ULP FSM coprocessor of the ESP32-S3.
//!
//! Only the instructions that this firmware needs. The bit positions follow
//! `ulp_insn` in ESP-IDF's `esp32s3/ulp.h`; the tests compare whole programs with
//! the output of its macro assembler. Addresses and branches count words.

pub const R0: u32 = 0;
pub const R3: u32 = 3;

/// Bus addresses of the registers that programs use.
pub const RTC_CNTL_ULP_CP_TIMER_REG: u32 = 0x6000_80FC;
pub const RTC_GPIO_IN_REG: u32 = 0x6000_8424;
/// The bit of GPIO 0 in it.
pub const RTC_GPIO_IN_NEXT_S: u32 = 10;

/// Which peripheral a register belongs to, and its word number there.
const fn register(address: u32) -> u32 {
    let peripheral = match address {
        0x6000_8000..0x6000_8400 => 0, // RTC_CNTL
        0x6000_8400..0x6000_8800 => 1, // RTC_IO
        _ => panic!("not an RTC register"),
    };
    (address / 4) & 0xFF | peripheral << 8
}
/// Reads bits `low..=high` of a register into R0.
pub const fn rd_reg(address: u32, low: u32, high: u32) -> u32 {
    register(address) | low << 18 | high << 23 | 2 << 28
}
pub const fn wr_reg_bit(address: u32, bit: u32, value: u32) -> u32 {
    register(address) | value << 10 | bit << 18 | bit << 23 | 1 << 28
}
/// Stops the timer that starts the program again (`I_END`). Does not halt.
pub const fn end() -> u32 {
    wr_reg_bit(RTC_CNTL_ULP_CP_TIMER_REG, 31, 0)
}
pub const fn halt() -> u32 {
    11 << 28
}
const fn alu_imm(select: u32, dest: u32, source: u32, value: u32) -> u32 {
    assert!(value <= 0xFFFF);
    dest | source << 2 | value << 4 | select << 21 | 1 << 26 | 7 << 28
}
pub const fn addi(dest: u32, source: u32, value: u32) -> u32 {
    alu_imm(0, dest, source, value)
}
pub const fn subi(dest: u32, source: u32, value: u32) -> u32 {
    alu_imm(1, dest, source, value)
}
pub const fn movi(dest: u32, value: u32) -> u32 {
    alu_imm(4, dest, 0, value)
}
/// Loads the low half of the word at `address_register + offset`.
pub const fn ld(dest: u32, address_register: u32, offset: u32) -> u32 {
    dest | address_register << 2 | offset << 10 | 13 << 28
}
/// Stores into the low half of the word at `address_register + offset`.
pub const fn st(source: u32, address_register: u32, offset: u32) -> u32 {
    source | address_register << 2 | 3 << 7 | offset << 10 | 4 << 25 | 6 << 28
}
/// Skips forward by `words` (from this instruction) when R0 is less than `value`.
pub const fn bl(words: u32, value: u32) -> u32 {
    assert!(value <= 0xFFFF && words < 0x80);
    value | words << 18 | 8 << 28
}
/// Jumps to the word `address`.
pub const fn bx(address: u32) -> u32 {
    address << 2 | 1 << 26 | 8 << 28
}
