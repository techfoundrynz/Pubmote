"""Random settings scripts with the answers of the C++ firmware's settings code.

usage: generate.py <settings_ref.exe> <fixed settings_ref.exe> <output.txt> [seed] [scripts per kind] [commands per script]
The checked-in file: generate.py settings_ref.exe fixed/settings_ref.exe ../../golden/settings/scripts.txt 1 12 25
The fixed program is built with the library of `nvs_ref/build.py --fixed`. The file has its answers. Only scripts that
cut the power may differ from the original.
Bigger runs: point SETTINGS_SCRIPTS at another output file and run `cargo test -p pm-app --test settings_golden`.

Not used: enum numbers that no firmware version had, and `paired_devices` blobs shorter than 80 bytes. The C code
then reads past its tables or uses memory it never set. Records with other than zero in the unused bytes of a
`PairedDevice`: the C code keeps them, the Rust code writes zeros.
"""
import random, subprocess, sys
from pathlib import Path

exe, fixed, out = sys.argv[1:4]
seed, count, length = [int(a) for a in (sys.argv[4:] + ['1', '12', '25'][len(sys.argv) - 4:])]
r = random.Random(seed)
U32 = 2**32 - 1
CHOICES = {'screen_rotation': 4, 'auto_off_time': 6, 'temp_units': 2, 'distance_units': 2, 'startup_sound': 3,
           'battery_display': 2, 'sec_stat_disp': 3, 'pocket_mode': 2, 'stats_dp': 2, 'dimming_mode': 5, 'led_mode': 3}
RECORDS = ['imu_off_x', 'imu_off_y', 'imu_off_z', 'imu_inv_x', 'imu_inv_y', 'imu_inv_z', 'imu_swap_xy', 'bl_level',
           'theme_color']


def stored():
    """What an older or a broken firmware may have left."""
    if r.random() < .5:
        yield f'set nvs settings_ver u32 {r.choice([0, 1, 2])} 0'
    for key, choices in CHOICES.items():
        if r.random() < .6:
            value = r.randrange(choices) + (r.choice([0, 256, 0x7f00]) if key == 'screen_rotation' else 0)
            kind = r.choice(['u32'] * 9 + ['u8', 'i32'])
            yield f'set nvs {key} {kind} {value % 256 if kind == "u8" else value} 0'
    for key in RECORDS:
        if r.random() < .5:
            yield f'set nvs {key} u32 {r.choice([0, 1, 2, 255, 256, 980, U32 - 500, r.randint(0, U32)])} 0'
    if r.random() < .8:
        for name, longest in (('ssid', 32), ('password', 64)):
            size = r.choice([0, 1, 8, longest, longest + 1])
            yield f'set nvs wifi_{name} str {size} {r.randint(1, 9)}'
            if r.random() < .9:
                length_key = 'wifi_ssid_l' if name == 'ssid' else 'wifi_key_l'
                yield f'set nvs {length_key} u32 {r.choice([size, size, size, size + 3, max(size - 1, 0), U32])} 0'
    if r.random() < .8:
        for key, values in (('paired_count', [0, 1, 2, 5, 5, 6, 255, 256]),
                            ('default_index', [0, 1, 4, 5, U32, U32 - 1, 255, 256]),
                            ('paired_blob_ver', [3, 3, 3, 3, 3, 0, 1, 2, 4])):
            if r.random() < .9:
                yield f'set nvs {key} u32 {r.choice(values)} 0'
        if r.random() < .9:
            yield r.choice([f's_store {r.randint(0, 9)}'] * 4 + [f'set nvs paired_devices blob {r.choice([81, 100])} 1'])
    if r.random() < .2:
        yield f'set nvs input_state blob {r.choice([1, 28, 31, 32, 33, 60])} {r.randint(1, 9)}'


def command():
    return r.choice([
        's_ssid', 's_password', 's_auto_off',
        f's_pair {r.randint(1, 8)}', f's_pair {r.randint(1, 8)}',
        f's_active {r.randint(0, 6)}', f's_delete {r.randint(0, 5)}',
        f's_replace {r.randint(1, 5)} {r.randint(0, 6)} {r.randint(-2, 5)}',
        f's_secret {r.randint(0, U32)}', f's_mode {r.randint(-1, 5)}', f's_paired {r.randint(1, 8)}',
        f's_calibrate {r.randint(0, 2000)} {r.randint(2100, 5000)} {r.randint(0, 5000)} {r.randint(0, 900)} '
        f'{r.choice([0, 1, 1.5, 3.25, -1])} {r.randint(0, 1)} {r.randint(0, 1)}',
        f's_pins {r.randint(-1, 12)} {r.randint(-1, 12)} {r.choice([-1, 0, 3, 14])} {r.randint(0, 1)}',
        f's_reset_axis {r.randint(0, 1)} {r.randint(0, 1)}',
        f's_imu {r.uniform(-2, 2):.4f} {r.uniform(-2, 2):.4f} {r.choice([0, .5, -.0125, 100, -1e6])} '
        + ' '.join(str(r.randint(0, 1)) for _ in range(4)),
        's_restart',
    ])


def script(kind):
    yield 'blank'
    yield 'init'
    if kind == 'full':  # Other data fills NVS, so writes fail.
        for i in range(4):
            yield f'set other big{i} blob {r.choice([3900, 3500, 3000])} {i + 1}'
    if kind != 'new':
        yield from stored()
    yield 's_init'
    if kind == 'full':
        for i in range(r.randint(20, 60)):
            yield f'set other fill{i} u32 {i} 0'
    for _ in range(length):
        if kind == 'power' and r.random() < .2:
            yield f'cut {r.randint(0, 12)} {r.choice([0, 4, 16, 31, 32, 64, 4096])}'
            for _ in range(r.randint(1, 2)):
                line = command()
                if line != 's_restart':
                    yield line
            yield 's_restart'
        else:
            yield command()
    yield 's_restart'


def run(program, lines):
    answers = subprocess.run([program], input='\n'.join(lines) + '\n', capture_output=True, text=True, check=True)
    answers = answers.stdout.splitlines()
    assert len(answers) == len(lines), (len(answers), len(lines))
    return answers


scripts = [(kind, list(script(kind))) for _ in range(count) for kind in ('new', 'stored', 'power', 'full')]
differ = 0
for kind, lines in scripts:
    if run(exe, lines) != run(fixed, lines):
        assert kind == 'power', 'without a power loss both do the same'
        differ += 1
lines = [line for _, script_lines in scripts for line in script_lines]
answers = run(fixed, lines)
Path('nvs_line.tmp').unlink(missing_ok=True)  # settings_ref leaves it
last = ''
with open(out, 'w', newline='\n') as f:
    for line, answer in zip(lines, answers):
        if line.startswith('s_'):
            # Not the calls to other modules and the number of flash operations.
            error, text, _, log, state, _, flash = answer.split(' ')
            answer = f'{error} {text} {log} {"=" if state == last else state} {flash}'
            last = state
        else:
            answer = answer.split(' ')[-1]
        f.write(f'{line} => {answer}\n')
print(len(lines), 'commands,', differ, 'of', len(scripts), 'scripts differ')
