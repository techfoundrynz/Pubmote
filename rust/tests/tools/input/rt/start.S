/* Bare-metal start for QEMU: register window handlers, FPU on, then cmain(). */
  .section .vectors,"ax"
  .align 1024
  .global _vecbase
_vecbase:
  .org 0x0
  s32e a0,a5,-16
  s32e a1,a5,-12
  s32e a2,a5,-8
  s32e a3,a5,-4
  rfwo
  .org 0x40
  l32e a0,a5,-16
  l32e a1,a5,-12
  l32e a2,a5,-8
  l32e a3,a5,-4
  rfwu
  .org 0x80
  s32e a0,a9,-16
  l32e a0,a1,-12
  s32e a1,a9,-12
  s32e a2,a9,-8
  s32e a3,a9,-4
  s32e a4,a0,-32
  s32e a5,a0,-28
  s32e a6,a0,-24
  s32e a7,a0,-20
  rfwo
  .org 0xC0
  l32e a0,a9,-16
  l32e a1,a9,-12
  l32e a2,a9,-8
  l32e a7,a1,-12
  l32e a3,a9,-4
  l32e a4,a7,-32
  l32e a5,a7,-28
  l32e a6,a7,-24
  l32e a7,a7,-20
  rfwu
  .org 0x100
  s32e a0,a13,-16
  l32e a0,a1,-12
  s32e a1,a13,-12
  s32e a2,a13,-8
  s32e a3,a13,-4
  s32e a4,a0,-48
  s32e a5,a0,-44
  s32e a6,a0,-40
  s32e a7,a0,-36
  s32e a8,a0,-32
  s32e a9,a0,-28
  s32e a10,a0,-24
  s32e a11,a0,-20
  rfwo
  .org 0x140
  l32e a0,a13,-16
  l32e a1,a13,-12
  l32e a2,a13,-8
  l32e a11,a1,-12
  l32e a3,a13,-4
  l32e a4,a11,-48
  l32e a5,a11,-44
  l32e a6,a11,-40
  l32e a7,a11,-36
  l32e a8,a11,-32
  l32e a9,a11,-28
  l32e a10,a11,-24
  l32e a11,a11,-20
  rfwu
  /* any other exception: exit with code 99 + cause */
  .org 0x300
  j bad
  .org 0x340
  j bad
  .org 0x3c0
  j bad
bad:
  j crash_entry

  .text
  .align 4
  .global _start
_start:
  movi a0,0
  movi a2,_vecbase
  wsr a2,vecbase
  movi a2,0
  wsr a2,windowbase
  rsync
  movi a2,1
  wsr a2,windowstart
  rsync
  movi a1,_stack_top
  movi a2,0xff
  wsr a2,cpenable
  rsync
  movi a2,0x40020
  wsr a2,ps
  rsync
  movi a2,_bss_start
  movi a3,_bss_end
2: bgeu a2,a3,3f
  movi a4,0
  s32i a4,a2,0
  addi a2,a2,4
  j 2b
3: movi a2, _tls
  wur a2, threadptr   /* errno is thread local */
  call4 cmain
  mov a3,a6
  movi a2,1
  simcall
1: j 1b

  /* Reports the cause, address and program counter of an unexpected exception. */
crash_entry:
  rsr a6, exccause
  rsr a7, excvaddr
  rsr a8, epc1
  movi a1, _stack_top
  movi a2, 0x40020
  wsr a2, ps
  rsync
  call4 crash
