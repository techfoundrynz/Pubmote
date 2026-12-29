/* The Windows build of QEMU computes madd.s and msub.s with an error of up to 1.2 units in the last
   place; the chip rounds the exact result once. These macros replace both with fma_soft() from fma.c.
   All registers keep their values. */
  .macro fused_op fd, fs, ft, negate
  wsr a2, excsave2
  movi a2, fma_save
  s32i a8, a2, 0
  s32i a9, a2, 4
  s32i a10, a2, 8
  s32i a11, a2, 12
  s32i a12, a2, 16
  s32i a13, a2, 20
  s32i a14, a2, 24
  s32i a15, a2, 28
  rsr a8, sar
  s32i a8, a2, 32
  rfr a10, \fs
  rfr a11, \ft
  rfr a12, \fd
  movi a13, \negate
  movi a8, fma_soft
  callx8 a8
  wfr \fd, a10
  l32i a8, a2, 32
  wsr a8, sar
  l32i a8, a2, 0
  l32i a9, a2, 4
  l32i a10, a2, 8
  l32i a11, a2, 12
  l32i a12, a2, 16
  l32i a13, a2, 20
  l32i a14, a2, 24
  l32i a15, a2, 28
  rsr a2, excsave2
  .endm
  .macro madd.s fd, fs, ft
  fused_op \fd, \fs, \ft, 0
  .endm
  .macro msub.s fd, fs, ft
  fused_op \fd, \fs, \ft, 1
  .endm
