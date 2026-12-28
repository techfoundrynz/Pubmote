#include "rt.h"
int simcall(int op, int a, int b, int c);
__asm__(".text\n.align 4\n.global simcall\nsimcall:\n entry a1,16\n simcall\n retw\n");
static char out[1024];
static int used;
static void flush(void) {
  simcall(4, 1, (int)out, used); // semihosting write to stdout
  used = 0;
}
static int put(char c, FILE *f) {
  out[used++] = c;
  if (used == sizeof out)
    flush();
  return (unsigned char)c;
}
static FILE file = FDEV_SETUP_STREAM(put, NULL, NULL, _FDEV_SETUP_WRITE);
FILE *stdin = &file;
FILE *stdout = &file;
FILE *stderr = &file;
extern void (*__init_start[])(void), (*__init_end[])(void);
int main(void);
int cmain(void) {
  for (void (**f)(void) = __init_start; f != __init_end; f++)
    (*f)();
  int r = main();
  flush();
  return r;
}
void _exit(int code) {
  flush();
  simcall(1, code, 0, 0);
  for (;;)
    ;
}
void crash(int cause, unsigned address, unsigned pc) {
  printf("exception %d, address %08x, pc %08x\n", cause, address, pc);
  _exit(99);
}
