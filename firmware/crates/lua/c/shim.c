/*
** The code that may raise a Lua error next to Rust. Lua errors are a longjmp,
** which must not jump over Rust frames, so Rust functions return a failure
** record and the jump starts here.
*/
#include "lauxlib.h"
#include "lstate.h"
#include "lua.h"
#include "lualib.h"

typedef struct Failure {
  int kind;  /* 0: message, 1: bad argument, 2: wrong type */
  int arg;
  const char *text;
} Failure;

/* In Rust. Returns the number of results, or a negative value on failure. */
int pm_lua_dispatch (lua_State *L, int slot, Failure *failure);
int pm_lua_over_budget (lua_State *L);

/* In Rust. The lowest address of the C stack, or 0 without a limit. */
size_t pm_lua_stack_end (lua_State *L);

/* Below this, the script gets the error "C stack overflow". It is enough for
** the deepest function of the 'game' table, 'texture' with 11 KB, and for
** interrupts. */
#define LOW (13 * 1024)
/* Below this, even the handling of an error ends. */
#define VERY_LOW (6 * 1024)

/* See pm_libc.h. 'luaE_checkcstack' raises the error if the number of calls is
** equal to the limit, and gives up if it is far above it. */
int pm_lua_max_calls (lua_State *L) {
  char here;
  size_t end = pm_lua_stack_end(L);
  size_t left = (size_t)&here - end;
  if (end == 0 || left > LOW)
    return 200;
  return left > VERY_LOW ? (int)getCcalls(L) : 0;
}

static int dispatch (lua_State *L, int slot) {
  Failure failure = {0, 0, ""};
  int results = pm_lua_dispatch(L, slot, &failure);
  if (results >= 0)
    return results;
  if (failure.kind == 1)
    return luaL_argerror(L, failure.arg, failure.text);
  if (failure.kind == 2)
    return luaL_typeerror(L, failure.arg, failure.text);
  return luaL_error(L, "%s", failure.text);
}

/* One C function per slot: a closure would use memory of the game's budget. */
#define SLOT(n) static int slot##n (lua_State *L) { return dispatch(L, n); }
SLOT(0) SLOT(1) SLOT(2) SLOT(3) SLOT(4) SLOT(5) SLOT(6) SLOT(7)
SLOT(8) SLOT(9) SLOT(10) SLOT(11) SLOT(12) SLOT(13) SLOT(14) SLOT(15)
SLOT(16) SLOT(17) SLOT(18) SLOT(19) SLOT(20) SLOT(21) SLOT(22) SLOT(23)
SLOT(24) SLOT(25) SLOT(26) SLOT(27) SLOT(28) SLOT(29) SLOT(30) SLOT(31)
static const lua_CFunction slots[] = {
  slot0, slot1, slot2, slot3, slot4, slot5, slot6, slot7,
  slot8, slot9, slot10, slot11, slot12, slot13, slot14, slot15,
  slot16, slot17, slot18, slot19, slot20, slot21, slot22, slot23,
  slot24, slot25, slot26, slot27, slot28, slot29, slot30, slot31};

/* Opens the libraries for a game, without the functions that load code, print,
** or reach around the limits of the VM. Then makes the 'game' table. */
int pm_lua_bootstrap (lua_State *L) {
  static const char *const blocked[] = {
    "dofile", "loadfile", "load", "collectgarbage", "pcall",
    "xpcall", "print", "warn", "setmetatable", "getmetatable"};
  const char *const *names = (const char *const *)lua_touserdata(L, 1);
  int i;
  luaL_requiref(L, "_G", luaopen_base, 1);
  lua_pop(L, 1);
  for (i = 0; i < (int)(sizeof(blocked) / sizeof(blocked[0])); i++) {
    lua_pushnil(L);
    lua_setglobal(L, blocked[i]);
  }
  luaL_requiref(L, "math", luaopen_math, 1);
  lua_pop(L, 1);
  luaL_requiref(L, "table", luaopen_table, 1);
  lua_pop(L, 1);
  luaL_requiref(L, "string", luaopen_string, 1);
  lua_pushnil(L);
  lua_setfield(L, -2, "dump");
  lua_pop(L, 1);
  lua_newtable(L);
  for (i = 0; names[i] != NULL; i++) {
    lua_pushcfunction(L, slots[i]);
    lua_setfield(L, -2, names[i]);
  }
  lua_setglobal(L, "game");
  return 0;
}

int pm_lua_get_global (lua_State *L) {
  lua_getglobal(L, (const char *)lua_touserdata(L, 1));
  return 1;
}

void pm_lua_hook (lua_State *L, lua_Debug *ar) {
  (void)ar;
  if (pm_lua_over_budget(L))
    luaL_error(L, "Game exceeded execution budget");
}
