/* Start code for run.py; the checks are in src/lib.rs. */
#include <stdio.h>
#include <stdlib.h>

/* From run.py: lines of golden/picolibc.txt, and the games. */
extern char lines[];
extern const char games[];

void check_line(const char *line);
int finish(const char *games);
void say(const char *text) { puts(text); }
void fail(void) { exit(2); }

int main(void) {
  __asm__ volatile("wsr.cpenable %0; rsync" : : "r"(1)); /* the FPU */
  for (char *line = lines; *line;) {
    char *end = line;
    while (*end != '\n')
      end++;
    *end = 0;
    check_line(line);
    line = end + 1;
  }
  return finish(games);
}
