#!/bin/sh
# usage: gen_console_golden.sh <esp-idf> <build dir>. Needs Linux, gcc and python3.
# Rebuilds tests/golden/console/{commands,sessions}.txt.
set -e
here=$(cd "$(dirname "$0")" && pwd)
console=$1/components/console
build=$2
mkdir -p "$build"
python3 "$here/gen_console_input.py" "$here/../../.." "$build/commands.inc" "$here/../golden/console/commands.txt" > "$build/input.txt"
gcc -std=gnu17 -O1 -w -funsigned-char -include "$here/console_shim/sdkconfig.h" -I"$build" -I"$here/console_shim" -I"$console" \
  -Dgettimeofday=fake_gettimeofday "$here/gen_console_golden.c" "$console/commands.c" "$console/split_argv.c" \
  "$console/linenoise/linenoise.c" "$console"/argtable3/*.c -lm -o "$build/gen_console"
"$build/gen_console" < "$build/input.txt" > "$here/../golden/console/sessions.txt"
