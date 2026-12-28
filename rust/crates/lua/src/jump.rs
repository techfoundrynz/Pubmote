//! `setjmp` and `longjmp` for the windowed Xtensa ABI, for Lua's error handling.
//!
//! The Tensilica code from newlib and picolibc. `longjmp` has ESP-IDF's change
//! (`esp_rom_longjmp.S`): interrupts are off while WINDOWSTART is written,
//! because WINDOWBASE can be different after a task switch.
//!
//! Copyright (c) 2001-2006 by Tensilica Inc.
//!
//! Permission is hereby granted, free of charge, to any person obtaining
//! a copy of this software and associated documentation files (the
//! "Software"), to deal in the Software without restriction, including
//! without limitation the rights to use, copy, modify, merge, publish,
//! distribute, sublicense, and/or sell copies of the Software, and to
//! permit persons to whom the Software is furnished to do so, subject to
//! the following conditions:
//!
//! The above copyright notice and this permission notice shall be included
//! in all copies or substantial portions of the Software.
//!
//! THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
//! EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
//! MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT.
//! IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
//! CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT,
//! TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE
//! SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

// `env` holds 17 words: the registers a0-a15 of the caller of `pm_setjmp`, as
// the window overflow handlers saved them, and its return address.
core::arch::global_asm!(
    r#"
    .section .text.pm_setjmp, "ax"
    .align 4
    // Nested calls push every other register window to the stack.
    .type pm_spill_windows, @function
pm_spill_windows:
    entry   a1, 48
    call12  1f
    retw
    .align 4
1:  entry   a1, 48
    mov     a12, a0
    entry   a1, 48
    mov     a12, a0
    entry   a1, 48
    mov     a12, a0
    entry   a1, 16
    mov     a8, a8
    retw
    .size   pm_spill_windows, . - pm_spill_windows

    .align 4
    .global pm_setjmp
    .type pm_setjmp, @function
pm_setjmp:
    entry   a1, 16
    call4   pm_spill_windows
    // The caller's a0-a3 are in the save area below our stack pointer.
    addi    a5, a1, -16
    l32i    a3, a5, 0
    l32i    a4, a5, 4
    s32i    a3, a2, 0
    s32i    a4, a2, 4
    l32i    a3, a5, 8
    l32i    a4, a5, 12
    s32i    a3, a2, 8
    s32i    a4, a2, 12
    // The rest, 0 to 8 registers, is at the end of its frame.
    extui   a3, a0, 30, 2
    blti    a3, 2, 3f
    l32i    a7, a1, 4
    slli    a4, a3, 4
    sub     a5, a7, a4
    addi    a6, a2, 16
    addi    a7, a7, -16
2:  l32i    a3, a5, 0
    l32i    a4, a5, 4
    s32i    a3, a6, 0
    s32i    a4, a6, 4
    l32i    a3, a5, 8
    l32i    a4, a5, 12
    s32i    a3, a6, 8
    s32i    a4, a6, 12
    addi    a5, a5, 16
    addi    a6, a6, 16
    blt     a5, a7, 2b
3:  // The save area at the caller's own stack pointer.
    l32i    a3, a1, 0
    l32i    a4, a1, 4
    s32i    a3, a2, 48
    s32i    a4, a2, 52
    l32i    a3, a1, 8
    l32i    a4, a1, 12
    s32i    a3, a2, 56
    s32i    a4, a2, 60
    s32i    a0, a2, 64
    movi    a2, 0
    retw
    .size   pm_setjmp, . - pm_setjmp

    .section .text.pm_longjmp, "ax"
    .align 4
    .global pm_longjmp
    .type pm_longjmp, @function
pm_longjmp:
    entry   a1, 16
    // Forget all windows but this one: WINDOWSTART = 1 << WINDOWBASE.
    rsr     a7, PS
    movi    a5, 0x1f
    or      a5, a7, a5
    wsr     a5, PS
    rsr     a5, WINDOWBASE
    movi    a4, 1
    ssl     a5
    sll     a4, a4
    wsr     a4, WINDOWSTART
    rsync
    wsr     a7, PS
    rsync

    l32i    a0, a2, 64
    addi    a7, a1, -16
    l32i    a4, a2, 0
    l32i    a5, a2, 4
    s32i    a4, a7, 0
    s32i    a5, a7, 4
    l32i    a4, a2, 8
    l32i    a5, a2, 12
    s32i    a4, a7, 8
    s32i    a5, a7, 12
    extui   a7, a0, 30, 2
    blti    a7, 2, 5f
    l32i    a8, a2, 52
    slli    a4, a7, 4
    sub     a6, a8, a4
    addi    a5, a2, 16
    addi    a8, a8, -16
4:  l32i    a7, a5, 0
    l32i    a4, a5, 4
    s32i    a7, a6, 0
    s32i    a4, a6, 4
    l32i    a7, a5, 8
    l32i    a4, a5, 12
    s32i    a7, a6, 8
    s32i    a4, a6, 12
    addi    a5, a5, 16
    addi    a6, a6, 16
    blt     a6, a8, 4b
5:  l32i    a7, a2, 4
    addi    a7, a7, -16
    l32i    a4, a2, 48
    l32i    a5, a2, 52
    s32i    a4, a7, 0
    s32i    a5, a7, 4
    l32i    a4, a2, 56
    l32i    a5, a2, 60
    s32i    a4, a7, 8
    s32i    a5, a7, 12
    // Return value, but never 0.
    movi    a2, 1
    movnez  a2, a3, a3
    retw
    .size   pm_longjmp, . - pm_longjmp
"#
);
