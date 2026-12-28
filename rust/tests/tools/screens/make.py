"""Record the texts that the C++ Stats and About screens show, for the Rust tests.

Takes the code from firmware/src/screens and runs it on an emulated ESP32-S3
with the C library of the C++ firmware:
    python make.py <toolchain dir> <qemu-system-xtensa>
"""
from pathlib import Path
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from xtensa import START, Xtensa

ROOT = HERE.parents[3]
SCREENS = ROOT / 'firmware/src/screens'


def between(text, start, end):
    first = text.index(start)
    return text[first:text.index(end, first)]


stats = (SCREENS / 'stats_screen.cpp').read_text(encoding='utf-8')
about = (SCREENS / 'about_screen.cpp').read_text(encoding='utf-8')
code = between(stats, '  // 2. Format speed string', '  bool connected =')
for local, name in (('char speed_str[16];', ''), ('char battery_str[32] = {0};', ''), ('char left_val[32] = "";', ''),
                    ('char left_lbl[16] = "";', '')):
    assert local in code
    code = code.replace(local, name)
original = '\n'.join([
    (ROOT / 'firmware/modules/support/src/conversion_utils.c').read_text().replace('#include', '//'),
    between(stats, 'static float snap_zero(', 'extern "C" void setup_menu_properties'),
    'static void format_stats(const Telemetry &telemetry, const Preferences &preferences, char (&speed_str)[16],\n'
    '                         char (&battery_str)[32], char (&left_val)[32], char (&left_lbl)[16]) {\n', code, '}',
    between(about, 'static const char *const charger_labels', 'void update_about_version_info()')])

with tempfile.TemporaryDirectory() as directory:
    (Path(directory) / 'original.inc').write_text(original)
    (Path(directory) / 'start.inc').write_text(START)
    machine = Xtensa(sys.argv[1], sys.argv[2], directory)
    code, output = machine.run([HERE / 'golden.cpp', machine.picolibc(['snprintf']), '-I' + directory])
lines = [line for line in output if line[1:2] == '\t']
if code or len(lines) != 2500:
    sys.exit(f'exit code {code}, {len(lines)} lines')
(HERE.parents[1] / 'golden/screens.txt').write_text('\n'.join(lines) + '\n', newline='\n')
print(f'{len(lines)} lines')
