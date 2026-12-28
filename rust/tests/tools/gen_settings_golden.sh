#!/bin/sh
# usage: gen_settings_golden.sh <esp-idf> <directory with cJSON.c 1.7.19> <build dir>. Needs Linux, gcc and python3.
# Rebuilds tests/golden/console/settings.txt from the C sources of this repository.
set -e
here=$(cd "$(dirname "$0")" && pwd)
root=$here/../../..
build=$3
mkdir -p "$build/remote" "$build/ui" "$build/imu"
for file in input_settings settings_api settings_console; do
  cp "$root/firmware/src/remote/$file.c" "$build/remote/"
done
cp "$root/firmware/src/imu/pose_brightness.h" "$build/imu/"
for stub in config.h remote/settings.h remote/settings_store.h remote/adc.h remote/remoteinputs.h remote/display.h \
  remote/led.h remote/powermanagement.h ui/device_preferences.h; do
  cp "$root/tests/shadow/$stub" "$build/$stub"
done
# The limits of the stick as in the firmware, not those of the test.
sed -e 's/STICK_MID_VAL 2048/STICK_MID_VAL 2046/' -e 's/STICK_DEADBAND 50/STICK_DEADBAND 10/' \
  -e "s|\"../firmware|\"$root/firmware|" "$root/tests/settings_console_test.c" > "$build/settings_console_test.c"
gcc -std=gnu11 -O1 -w -I"$build" -I"$root/firmware/src/remote" -I"$root/firmware/modules/config/include" \
  -I"$root/firmware/modules/settings/include" -I"$2" "$here/gen_settings_golden.c" "$2/cJSON.c" \
  "$1/components/console/split_argv.c" -lm -o "$build/gen_settings"
python3 "$here/gen_settings_input.py" | "$build/gen_settings" > "$here/../golden/console/settings.txt"
