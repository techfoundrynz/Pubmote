/*
** Included before every Lua source file. Replaces the C library functions that
** Lua uses with the Rust versions in src/libc.rs, so the vendored files stay
** unchanged and numbers look the same on the remote and on a PC. The toolchain's
** own C library cannot be used on the remote: its 'errno' is thread-local, and
** esp-rtos keeps the task pointer in that register.
*/
#ifndef PM_LIBC_H
#define PM_LIBC_H

#include <ctype.h>
#include <errno.h>
#include <locale.h>
#include <math.h>
#include <setjmp.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* Lua formats exactly one value per call. */
int pm_format_int (char *out, size_t size, const char *format, int value);
int pm_format_float (char *out, size_t size, const char *format, double value);
int pm_format_text (char *out, size_t size, const char *format, const char *value);
int pm_format_pointer (char *out, size_t size, const char *format, const void *value);

/*
** Lua counts nested C calls and stops at 200. Those can need 170 KB, more than
** the thread of the games has. So the limit follows the stack that is left.
** Each place in Lua that uses this name has the state in 'L'.
*/
struct lua_State;
int pm_lua_max_calls (struct lua_State *L);
#define LUAI_MAXCCALLS pm_lua_max_calls(L)
/* The same for the parts of a search pattern, where Lua has 200 as well. */
#define MAXCCALLS 100

#undef snprintf
#define snprintf(out, size, format, value) \
  _Generic((value), int: pm_format_int, double: pm_format_float, \
           char *: pm_format_text, const char *: pm_format_text, \
           void *: pm_format_pointer, const void *: pm_format_pointer)(out, size, format, value)

float pm_strtof (const char *text, char **end);
#undef strtof
#define strtof pm_strtof
#define lua_getlocaledecpoint() '.'

int pm_strcmp (const char *a, const char *b);
int pm_strncmp (const char *a, const char *b, size_t size);
char *pm_strcpy (char *to, const char *from);
char *pm_strchr (const char *text, int c);
char *pm_strpbrk (const char *text, const char *set);
size_t pm_strspn (const char *text, const char *set);
void *pm_memchr (const void *data, int c, size_t size);
#undef strcmp
#undef strncmp
#undef strcpy
#undef strchr
#undef strpbrk
#undef strspn
#undef strcoll
#undef memchr
#define strcmp pm_strcmp
#define strncmp pm_strncmp
#define strcpy pm_strcpy
#define strchr pm_strchr
#define strpbrk pm_strpbrk
#define strspn pm_strspn
#define strcoll pm_strcmp  /* only the "C" locale exists */
#define memchr pm_memchr
char *pm_strstr (const char *text, const char *part);
#undef strstr
#define strstr pm_strstr

int pm_isalnum (int c);
int pm_isalpha (int c);
int pm_iscntrl (int c);
int pm_isdigit (int c);
int pm_isgraph (int c);
int pm_islower (int c);
int pm_ispunct (int c);
int pm_isspace (int c);
int pm_isupper (int c);
int pm_isxdigit (int c);
int pm_tolower (int c);
int pm_toupper (int c);
#undef isalnum
#undef isalpha
#undef iscntrl
#undef isdigit
#undef isgraph
#undef islower
#undef ispunct
#undef isspace
#undef isupper
#undef isxdigit
#undef tolower
#undef toupper
#define isalnum pm_isalnum
#define isalpha pm_isalpha
#define iscntrl pm_iscntrl
#define isdigit pm_isdigit
#define isgraph pm_isgraph
#define islower pm_islower
#define ispunct pm_ispunct
#define isspace pm_isspace
#define isupper pm_isupper
#define isxdigit pm_isxdigit
#define tolower pm_tolower
#define toupper pm_toupper

float pm_acosf (float x);
float pm_asinf (float x);
float pm_atan2f (float y, float x);
float pm_ceilf (float x);
float pm_cosf (float x);
float pm_expf (float x);
float pm_floorf (float x);
float pm_fmodf (float x, float y);
float pm_frexpf (float x, int *exponent);
float pm_ldexpf (float x, int exponent);
float pm_logf (float x);
float pm_log2f (float x);
float pm_log10f (float x);
float pm_powf (float x, float y);
float pm_sinf (float x);
float pm_sqrtf (float x);
float pm_tanf (float x);
#undef acosf
#undef asinf
#undef atan2f
#undef ceilf
#undef cosf
#undef expf
#undef floorf
#undef fmodf
#undef frexpf
#undef ldexpf
#undef logf
#undef log2f
#undef log10f
#undef powf
#undef sinf
#undef sqrtf
#undef tanf
#define acosf pm_acosf
#define asinf pm_asinf
#define atan2f pm_atan2f
#define ceilf pm_ceilf
#define cosf pm_cosf
#define expf pm_expf
#define floorf pm_floorf
#define fmodf pm_fmodf
#define frexpf pm_frexpf
#define ldexpf pm_ldexpf
#define logf pm_logf
#define log2f pm_log2f
#define log10f pm_log10f
#define powf pm_powf
#define sinf pm_sinf
#define sqrtf pm_sqrtf
#define tanf pm_tanf

/* A PC keeps the C library's own version. */
#if defined(__XTENSA__)
int pm_setjmp (jmp_buf env) __attribute__((returns_twice));
void pm_longjmp (jmp_buf env, int value) __attribute__((noreturn));
#undef setjmp
#undef longjmp
#define setjmp pm_setjmp
#define longjmp pm_longjmp
#endif

#if defined(__GNUC__)
void pm_abort (void) __attribute__((noreturn));
#else
__declspec(noreturn) void pm_abort (void);
#endif
#undef abort
#define abort pm_abort

/* No console and no files: 'print' and file loading are not offered to games. */
#define lua_writestring(s,l) ((void)(s), (void)(l))
#define lua_writeline() ((void)0)
#define lua_writestringerror(s,p) ((void)(s), (void)(p))
#undef stdin
#undef getc
#undef feof
#undef ferror
#define stdin ((FILE *)0)
#define fopen(name,mode) ((void)(name), (FILE *)0)
#define freopen(name,mode,file) ((void)(file), (FILE *)0)
#define fclose(file) ((void)(file), 0)
#define fread(to,size,count,file) ((void)(to), (void)(file), (size_t)0)
#define getc(file) ((void)(file), EOF)
#define feof(file) ((void)(file), 1)
#define ferror(file) ((void)(file), 0)
#define strerror(error) ((void)(error), "no files")
/* Only for 'luaL_newstate', which nobody calls: a VM gets its own allocator. */
#define realloc(block,size) ((void)(block), (void)(size), (void *)0)
#define free(block) ((void)(block))
extern int pm_errno;
#undef errno
#define errno pm_errno

struct lua_State;
unsigned int pm_lua_seed (struct lua_State *L);
#define luai_makeseed() pm_lua_seed(L)

#endif
