"""Command lines for gen_settings_golden.c: valid and wrong patches, always the same ones."""
import json, random

random.seed(20)
NUMBERS = {
    'js_x_gpio': (-2, 4), 'js_y_gpio': (-2, 4), 'btn1_gpio': (-2, 4), 'btn1_level': (-1, 2), 'bl_level': (8, 257),
    'screen_rotation': (-1, 4), 'theme_color': (-1, 16777216), 'battery_display': (-1, 2), 'sec_stat_disp': (-1, 3),
    'dimming_mode': (-1, 5), 'auto_off_time': (-1, 6), 'pocket_mode': (-1, 2), 'temp_units': (-1, 2),
    'distance_units': (-1, 2), 'startup_sound': (-1, 3), 'stats_dp': (-1, 2), 'led_mode': (-1, 3),
    'stick_x_min': (-1, 65536), 'stick_x_max': (-1, 65536), 'stick_x_center': (-1, 65536),
    'stick_y_min': (-1, 65536), 'stick_y_max': (-1, 65536), 'stick_y_center': (-1, 65536),
    'stick_deadband': (-1, 65536), 'stick_expo': (-1, 10001), 'stick_invert_x': (-1, 2), 'stick_invert_y': (-1, 2),
    'imu_offset_x': (-1000001, 1000001), 'imu_offset_y': (-1000001, 1000001), 'imu_offset_z': (-1000001, 1000001),
    'imu_invert_x': (-1, 2), 'imu_invert_y': (-1, 2), 'imu_invert_z': (-1, 2), 'imu_swap_xy': (-1, 2),
    'default_board': (-2, 5),
}
TEXTS = ['', 'home', ' a "b" \\ c ', 'caf\u00e9 \u4e2d\U0001f600', 'x' * 32, 'x' * 33, 'x' * 64, 'x' * 65, '\u00e9' * 16,
         '\u00e9' * 17, 'tab\there', '\u007f']
OTHERS = [None, True, False, 1.5, 1e300, -0.0, '1', [], {}, [[]], [{}], [{'a': []}], [{'a': {}}]]


def board():
    item = {'mac': ':'.join(random.choice(['%02X', '%02x']) % random.choice([0, 1, 0xAB, 255]) for _ in range(6)),
            'transport': random.choice([0, 1, 1, 0, 2]) if random.random() < .1 else random.randint(0, 1),
            'channel': random.choice([0, 1, 14, 127]) if random.random() < .97 else 128,
            'secret': random.choice([0, 1, 123456, 2147483648, 4294967295]) if random.random() < .97 else 4294967296,
            'vehicle': random.randint(0, 4) if random.random() < .97 else 5}
    if random.random() < .1:
        item[random.choice(list(item))] = random.choice(OTHERS + ['AA:BB:CC:DD:EE:F', 'AA-BB:CC:DD:EE:FF', 'AA:BB:CC:DD:EE:FG'])
    if random.random() < .05:
        del item[random.choice(list(item))]
    if random.random() < .05:
        item['more'] = 1
    items = list(item.items())
    if random.random() < .2:
        random.shuffle(items)
    return dict(items)


def value(key):
    if random.random() < .04:
        return random.choice(OTHERS)
    if key in ('wifi_ssid', 'wifi_password'):
        return random.choice(TEXTS)
    if key == 'paired_boards':
        return [board() for _ in range(random.choice([0, 1, 1, 2, 3, 5, 6]) if random.random() < .5 else 1)]
    low, high = NUMBERS[key]
    if random.random() < .06:
        return random.choice([low, high])
    return random.randint(low + 1, high - 1)


def quoted(text):
    """As firmware_tool sends it: backslashes and quotes escaped, in quotes."""
    return '"' + text.replace('\\', '\\\\').replace('"', '\\"') + '"'


KEYS = ['wifi_ssid', 'wifi_password', *NUMBERS, 'paired_boards']
lines = [
    'settings r1', 'settings', 'settings a b', 'settings ""', 'settings "has space"', 'settings ' + 'i' * 32,
    'settings ' + 'i' * 33, 'settings \u00e9', 'save_settings', 'save_settings {} id more', 'save_settings {}',
    'save_settings {} "bad id"', 'save_settings {} r1-a_B',
]
raw = ['', ' ', '{} garbage', '[]', 'null', '{', '}', '{}}', '{"unknown":1}', '{"":1}', '{"BL_LEVEL":20}', '\ufeff{"bl_level":21}',
       '{"wifi_ssid":{"nested":{}}}', '{"wifi_ssid":[[[[]]]]}', '{"wifi_ssid":"bad\\u0000suffix"}',
       '{"wifi_ssid\\u0000suffix":"bad"}', '{"wifi_ssid":"literal \\\\u0000"}', '{"wifi_ssid":"[{[{"}', '{"wifi_ssid":"a\\u00',
       '{"wifi_ssid":"first","wifi_ssid":"duplicate"}', '{"js_x_gpio":1e0,"js_y_gpio":2.0}', '{"bl_level":0x20}', '{"bl_level":2e1}',
       '{"bl_level":1e999}', '{"bl_level":-0}', '{"stick_x_min":-0}', '{"wifi_ssid":"\\uD83D\\uDE00"}', '{"wifi_ssid":"\\uD83D"}',
       '{"wifi_ssid":"\\uzzzzabc"}', '{"wifi_ssid":"a\\/b\\tc"}', '{"paired_boards":[],"default_board":-1}', '{"default_board":0}',
       ' { "bl_level" : 30 , "temp_units" : 1 } ', '{"bl_level":30,}', '{"bl_level" 30}', "{'bl_level':30}",
       '{"wifi_ssid":"%s"}' % ('y' * 2033), '{"wifi_ssid":"%s"}' % ('y' * 2032), '{"wifi_password":"%s"}' % ('\\u0041' * 64)]
lines += ['save_settings ' + quoted(text) for text in raw]
for number in range(420):
    keys = random.sample(KEYS, random.choice([1, 1, 2, 3, 6, 12]))
    patch = {key: value(key) for key in keys}
    text = json.dumps(patch, separators=(',', ':'), ensure_ascii=random.random() < .5)
    # A NUL would end the line in C.
    lines.append(f'save_settings {quoted(text)} r{number}')
import sys
sys.stdout.reconfigure(encoding='utf-8', newline='\n')
print('\n'.join(lines))
