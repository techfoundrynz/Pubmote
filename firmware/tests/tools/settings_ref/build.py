"""Builds settings_ref.exe: the settings code of the C++ firmware on the original ESP-IDF NVS library.

usage: build.py <repository> <output dir of ../nvs_ref/build.py> <output dir>
"""
import glob, re, subprocess, sys
from pathlib import Path

repo, nvs, out, here = Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3]), Path(__file__).parent.resolve()
firmware = repo / 'firmware'
src = out / 'src'
(src / 'remote').mkdir(parents=True, exist_ok=True)
settings = (firmware / 'src/remote/settings.c').read_text(encoding='utf-8')
# MSVC has no variable length arrays.
for name in ('ssid', 'password'):
    old = f'  char {name}[{name}_length + 1];\n  size_t required_size = sizeof({name});'
    assert old in settings
    settings = settings.replace(old, f'  size_t required_size = {name}_length + 1;\n'
                                     f'  char *{name} = _alloca(required_size);')
(src / 'settings.c').write_text(settings, encoding='utf-8')
for path in ('src/remote/settings.h', 'src/remote/input_settings.h', 'src/remote/input_settings.c',
             'modules/settings/src/settings_state.c', 'modules/settings_store/src/settings_store.c'):
    (src / Path(path).name).write_text((firmware / path).read_text(encoding='utf-8'), encoding='utf-8')
adc = (firmware / 'src/remote/adc.h').read_text(encoding='utf-8')
adc = re.findall(r'^#define STICK_(?!ADC).*$', adc, re.M)
(src / 'remote/adc.h').write_text('\n'.join(['#pragma once', *adc, '#define INVERT_X_AXIS 0', '#define INVERT_Y_AXIS 0']))
# Everything these declare is in ref.h.
for name in ('connection', 'powermanagement', 'settings_api', 'remoteinputs', 'esp_now', 'esp_system', 'remote/display',
             'remote/espnow', 'remote/remoteinputs', 'remote/stats', 'remote/comms', 'imu/pose_brightness',
             'freertos/FreeRTOS'):
    path = src / (name + '.h')
    path.parent.mkdir(exist_ok=True)
    path.write_text('#pragma once\n')
api = ('int settings_save_device_preferences(void);\nint settings_save_string(const char *key, const char *value);\n')
(src / 'settings_api.h').write_text('#pragma once\n' + api)
# The pins of the default board of crates/board/build.rs, pingumote_esp32s3_touch_amoled_132.
board = '/DI2C_SDA=18 /DI2C_SCL=17 /DHOR_RES=466 /DVER_RES=466 /DJOYSTICK_Y=10 /DPRIMARY_BUTTON=3 /DIMU_QMI8658=1 ' \
        '/DIMU_SWAP_XY=1 /DIMU_INVERT_Z=1'
vcvars = glob.glob(r'C:\Program Files*\Microsoft Visual Studio\2022\*\VC\Auxiliary\Build\vcvars64.bat')[0]
stubs = here.parent / 'nvs_ref/stubs'
includes = ' '.join(f'/I"{p}"' for p in (src, stubs, nvs / 'src', here, firmware / 'modules/config/include',
                                        firmware / 'modules/settings/include',
                                        firmware / 'modules/settings_store/include'))
flags = f'/nologo /EHsc /O2 /W0 /utf-8 /DLINUX_TARGET /DNO_DEBUG_STORAGE /D_CRT_SECURE_NO_WARNINGS {includes}'
c_files = ' '.join(f'"{src / n}"' for n in ('settings.c', 'settings_state.c', 'settings_store.c', 'input_settings.c'))
objects = ' '.join(f'"{p}"' for p in nvs.glob('*.obj') if p.name != 'nvs_ref.obj')
command = (f'"{vcvars}" >nul && cl /c {flags} /std:c17 {board} /FI"{stubs / "compat.h"}" /FI"{here / "ref.h"}" {c_files} /Fo"{out}\\\\" && '
           f'cl {flags} /std:c++20 /FI"{stubs / "compat.h"}" "{here / "settings_ref.cpp"}" '
           + ' '.join(f'"{out / n}.obj"' for n in ('settings', 'settings_state', 'settings_store', 'input_settings'))
           + f' {objects} /Fo"{out}\\\\" /Fe"{out / "settings_ref.exe"}"')
(out / 'build.bat').write_text('@' + command + '\n')
sys.exit(subprocess.run([str(out / 'build.bat')], shell=True).returncode)
