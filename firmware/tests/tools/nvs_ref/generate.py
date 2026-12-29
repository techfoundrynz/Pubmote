"""Random NVS scripts with the answers of the original ESP-IDF library.

usage: generate.py <nvs_ref.exe> <fixed nvs_ref.exe> <output.txt> [seed] [scripts per kind] [commands per script]
The checked-in file: generate.py nvs_ref.exe fixed/nvs_ref.exe ../../golden/nvs/scripts.txt 1 14 120
The fixed library (build.py --fixed) has the one correction of the Rust code. A script in which it answers
differently starts with a "# fixed" line and has the answers of the fixed library. Only scripts that cut the power
may differ. The unchanged library must read every partition that the fixed one leaves after a power loss: with the
same values and without a change to a single byte.
Bigger runs: point NVS_SCRIPTS at another output file and run `cargo test -p pm-hal --test nvs`.
"""
import random, subprocess, sys, tempfile
from pathlib import Path

exe, fixed, out = sys.argv[1:4]
seed, count, length = [int(a) for a in (sys.argv[4:] + ['1', '14', '120'][len(sys.argv) - 4:])]
r = random.Random(seed)
RANGES = {'u8': (0, 2**8 - 1), 'i8': (-2**7, 2**7 - 1), 'u16': (0, 2**16 - 1), 'i16': (-2**15, 2**15 - 1),
          'u32': (0, 2**32 - 1), 'i32': (-2**31, 2**31 - 1), 'u64': (0, 2**64 - 1), 'i64': (-2**63, 2**63 - 1)}
TYPES = [*RANGES, 'str', 'blob']
# What the firmware and the Wi-Fi driver keep in NVS.
FIRMWARE = [('nvs', k, 'u32') for k in ('settings_version', 'settings_ver', 'bl_level', 'theme_color', 'auto_off_time',
                                       'imu_off_x', 'paired_count', 'default_index', 'paired_blob_ver', 'wifi_ssid_l')]
FIRMWARE += [('nvs', 'wifi_ssid', 'str'), ('nvs', 'wifi_password', 'str'), ('nvs', 'paired_devices', 'blob'),
             ('nvs', 'input_state', 'blob'), ('nvs', 'charge_profile', 'blob'), ('nvs.net80211', 'sta.ssid', 'blob'),
             ('nvs.net80211', 'sta.pswd', 'blob'), ('nvs.net80211', 'opmode', 'u8'), ('phy', 'cal_data', 'blob'),
             ('phy', 'cal_mac', 'blob'), ('phy', 'cal_version', 'u32')]
SIZES = {'paired_devices': 80, 'input_state': 32, 'charge_profile': 200, 'sta.ssid': 36, 'sta.pswd': 65,
         'cal_data': 1904, 'cal_mac': 6}


def value(t, sizes):
    if t in RANGES:
        low, high = RANGES[t]
        return f'{r.choice([low, high, 0, 1, r.randint(low, high)])} 0'
    return f'{r.choice(sizes)} {r.randint(1, 5)}'


def script(kind):
    yield 'blank'
    if r.random() < .9:
        yield 'init'
    names = ['a', 'nvs', 'ns_15_chars_max'] + (['ns_16_chars_long'] if r.random() < .2 else [])
    keys = ['k%d' % i for i in range(r.choice([3, 8, 30]))] + ['key_15_chars_ok', 'key_16_chars_bad']
    small = [0, 1, 5, 31, 32, 33, 64, 100, 300]
    big = small + [500, 1000, 3967, 3968, 3999, 4000, 4001, 6000, 8000, 12000, 15900, 16000, 16001]
    sizes = {'small': small, 'big': big, 'power': small + [700, 1500, 4100, 5000], 'corrupt': small + [900, 4500]}
    armed = 0
    for _ in range(length):
        x = r.random()
        if kind == 'firmware' or kind == 'firmware_power':
            ns, key, t = r.choice(FIRMWARE)
            line = f'{ns} {key} {t} ' + (f'{SIZES[key]} {r.randint(1, 9)}' if key in SIZES else value(t, [5, 20, 60]))
        else:
            ns, key = r.choice(names), r.choice(keys)
            # A few keys change type on purpose, most keep one.
            t = r.choice(TYPES) if r.random() < .3 else TYPES[hash_name(key) % 10]
            line = f'{ns} {key} {t} {value(t, sizes[kind])}'
        if 'power' in kind and not armed and r.random() < .15:
            armed = r.randint(1, 6)
            yield f'cut {r.choice([0, 1, 2, 3, 4, 5, 8, r.randint(0, 80), r.randint(0, 400)])} ' \
                  f'{r.choice([0, 1, 4, 8, 16, 24, 28, 31, 32, 100, 2048, r.randint(0, 4096)])}'
        elif armed:
            armed -= 1
            if not armed:
                yield 'reboot'
                yield 'stats'
                for ns, key, t in sorted({(l.split()[1], l.split()[2], l.split()[3]) for l in seen[-12:]}):
                    yield f'get {ns} {key} {t}'
        if kind == 'corrupt' and x < .12:
            offset = r.randint(0, 0x4fff) if r.random() < .5 else r.randint(0, 4) * 4096 + r.randint(0, 700)
            yield f'poke {offset} {r.choice([0, 0xff, r.randint(0, 255)]):x}'
            if r.random() < .6:
                yield 'reboot'
        if x < .62:
            seen.append('set ' + line)
            yield 'set ' + line
        elif x < .80:
            yield 'get ' + ' '.join(line.split()[:3])
        elif x < .84:
            yield 'find ' + ' '.join(line.split()[:2])
        elif x < .93:
            yield 'del ' + ' '.join(line.split()[:2])
        elif x < .94:
            yield 'delall ' + line.split()[0]
        elif x < .97:
            yield 'stats'
        elif x < .995:
            yield 'reboot'
        else:
            yield 'erase'
            if r.random() < .8:
                yield 'init'


def hash_name(text):
    return sum(ord(c) * (i + 1) for i, c in enumerate(text))


def run(program, lines):
    answers = subprocess.run([program], input='\n'.join(lines) + '\n', capture_output=True, text=True, check=True)
    answers = answers.stdout.splitlines()
    assert len(lines) == len(answers), (len(lines), len(answers))
    return answers


scripts, seen = [], []
for kind in ('small', 'big', 'firmware', 'firmware_power', 'power', 'corrupt'):
    for _ in range(count):
        seen.clear()
        scripts.append((kind, list(script(kind))))

differ = 0
with open(out, 'w', newline='\n') as f, tempfile.TemporaryDirectory() as folder:
    images = 0
    for kind, lines in scripts:
        answers, original = run(fixed, lines), run(exe, lines)
        if answers != original:
            assert 'power' in kind, 'without a power loss both libraries do the same'
            differ += 1
            f.write('# fixed\n')
        f.writelines(f'{l} => {a}\n' for l, a in zip(lines, answers))
        if 'power' not in kind:
            continue
        # The partition after every start, then a start and all values with both libraries.
        with_saves, paths = [], []
        for line in lines:
            with_saves.append(line)
            if line == 'reboot':
                paths.append(Path(folder, f'{images + len(paths)}.bin').as_posix())
                with_saves.append('save ' + paths[-1])
        images += len(paths)
        run(fixed, with_saves)
        gets = sorted({'get ' + ' '.join(l.split()[1:4]) for l in lines if l.startswith('set ')})
        for path in paths:
            check = ['blank', 'load ' + path, 'reboot', *gets, 'stats']
            answers = run(exe, check)
            assert answers == run(fixed, check), path
            assert len({a.split()[-1] for a in answers[1:]}) == 1, 'the original library changed ' + path
print(sum(len(lines) for _, lines in scripts), 'commands,', differ, 'of', len(scripts), 'scripts differ,', images,
      'partitions read by the original library')
