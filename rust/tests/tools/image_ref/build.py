"""Builds image_ref.exe with the original image check of ESP-IDF, runs it on damaged images and writes the golden file.

usage: build.py <esp-idf dir> <output dir> <golden file>

Golden lines: `image <hex>` starts a group. The following lines are the cases of this image:
<partition size> <chip revision> <block revision> <flags> <offset:byte,..|-> <esp_err_t> <image length>
Flags: 1 = ignore the maximum chip revision, 2 = ignore the maximum block revision.
"""
import glob, hashlib, random, re, struct, subprocess, sys
from pathlib import Path

idf, out, golden, here = Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3], Path(__file__).parent
out.mkdir(parents=True, exist_ok=True)
source = idf / 'components/bootloader_support/src'
image = (source / 'esp_image_format.c').read_text(encoding='utf-8')
loader = (source / 'bootloader_common_loader.c').read_text(encoding='utf-8')


def function(text, name):
    found = re.findall(rf'^(?:static |bool |esp_err_t )[^\n;]*\b{name}\([^;{{]*?\)\n\{{.*?^\}}', text, re.M | re.S)
    assert len(found) == 1, (name, len(found))
    return found[0] + '\n'


names = ['verify_image_header', 'process_image_header', 'process_segments', 'process_segment', 'process_segment_data',
         'verify_segment_header', 'should_map', 'should_load', 'process_appended_hash_and_sig', 'process_checksum',
         'verify_simple_hash', 'image_load', 'esp_image_verify']
bodies = [function(image, n) for n in names if n != 'should_load']
prototypes = [re.sub(r'\n\{.*', ';\n', b, flags=re.S) for b in bodies]
macros = image[image.index('#define FAIL_LOAD'):image.index('static esp_err_t process_image_header')]
struct_text = re.search(r'^typedef struct \{\n    int segment;.*?\} process_segment_data_t;', image, re.M | re.S).group(0)
checks = [function(loader, f'bootloader_common_check_{n}') for n in
          ('chip_revision_validity', 'efuse_blk_validity', 'chip_validity')]
text = '\n'.join([macros, 'static bool should_load(uint32_t a) { return false; }', struct_text] + checks + prototypes + bodies)
# MSVC has no zero-size or `intptr_t` problems here: addresses only get compared.
(out / 'image_functions.inc').write_text(text, encoding='utf-8')
vcvars = glob.glob(r'C:\Program Files*\Microsoft Visual Studio\2022\*\VC\Auxiliary\Build\vcvars64.bat')[0]
(out / 'build.bat').write_text(f'@"{vcvars}" >nul && cl /nologo /std:c17 /O2 /W0 /D_CRT_SECURE_NO_WARNINGS /I"{out}" '
                               f'"{here / "image_ref.c"}" /Fo"{out}\\\\" /Fe"{out / "image_ref.exe"}"\n')
subprocess.run([str(out / 'build.bat')], shell=True, check=True)

rnd = random.Random(1)


def finish(body, hashed):
    """Adds the checksum and the hash to header and segments. Leaves a body alone whose segments do not fit."""
    count, at, xor = body[1], 24, 0xEF
    for _ in range(count):
        if at + 8 > len(body):
            return body
        size = struct.unpack_from('<I', body, at + 4)[0]
        for byte in body[at + 8:at + 8 + size]:
            xor ^= byte
        at += 8 + size
    body = body[:at] + bytes(15 - at % 16) + bytes([xor])
    return body + (hashlib.sha256(body).digest() if hashed else b'')


def build(segments, hashed=1, min_rev=0, max_rev=99, block_min=0, block_max=199, count=None):
    head = struct.pack('<BBBBIBBBBHBHH4sB', 0xE9, len(segments) if count is None else count, 2, 0x4F, 0x40375000, 0xEE,
                       0, 0, 0, 9, 0, min_rev, max_rev, bytes(4), hashed)
    body = head
    for index, (load, size) in enumerate(segments):
        data = bytearray(rnd.randbytes(size))
        if index == 0 and size >= 180:
            struct.pack_into('<HH', data, 176, block_min, block_max)
        at = len(body) + 8
        if load in (0x3C000000, 0x42000000):
            load += at
        body += struct.pack('<II', load, size) + data
    return finish(body, hashed)


layout = [(0x3C000000, 188), (0x3FC90000, 20), (0x42000000, 40), (0x40374000, 0), (0x600FE000, 12)]
images = [build(layout), build(layout, hashed=0), build(layout, min_rev=2, max_rev=2, block_min=101, block_max=103),
          build([(0x3FC90000, 188)] + [(0x3FC90000, 4)] * 15), build([(0x3FC90000, 188)] + [(0x3FC90000, 4)] * 16),
          build([(0x3C000000, 188)], max_rev=65535, block_max=65535), build([(0x3C000000, 188)], max_rev=0, block_max=0)]
no_segments = finish(images[0][:1] + b'\0' + images[0][2:24], 1)
images.append(no_segments)
lines, questions = [], []


def ask(image, patch=(), size=0x6F0000, rev=2, block=103, flags=0):
    data = bytearray(image)
    for offset, byte in patch:
        data[offset] = byte
    questions.append(f'{size} {rev} {block} {flags} {data.hex()}')
    lines.append(f'{size} {rev} {block} {flags} ' + (','.join(f'{o}:{b:02x}' for o, b in patch) or '-'))


for image in images:
    lines.append('image ' + image.hex())
    for size in (0x6F0000, len(image), len(image) - 1, len(image) + 1, 0x1000000, 0x1000001):
        ask(image, size=size)
    for rev, block, flags in [(r, b, f) for r in (0, 1, 2, 3, 100) for b in (0, 100, 101, 103, 104, 200) for f in range(4)]:
        ask(image, rev=rev, block=block, flags=flags)
    important = list(range(32)) + [len(image) - 1 - i for i in range(40)]
    for offset in important:
        ask(image, [(offset, image[offset] ^ (1 << rnd.randrange(8)))])
        ask(image, [(offset, rnd.randrange(256))])
    for _ in range(60):
        ask(image, [(rnd.randrange(len(image)), rnd.randrange(256)) for _ in range(rnd.randrange(1, 4))])
# The same damage with a checksum and hash that fit it, so that the later checks decide.
base = images[0]
for offset, value in [(12, 5), (13, 1), (24 + 3, 0x42), (24, 0x24), (24 + 4, 187), (24 + 4, 192), (24 + 7, 1),
                      (220, 1), (221, 0xFF), (1, 4), (1, 3), (1, 6), (0, 0xE8), (23, 0), (23, 2)]:
    changed = bytearray(base)
    changed[offset] = value
    changed = finish(bytes(changed), changed[23])
    lines.append('image ' + changed.hex())
    ask(changed)
answers = subprocess.run([str(out / 'image_ref.exe')], input='\n'.join(questions) + '\n', capture_output=True, text=True,
                         check=True).stdout.splitlines()
assert len(answers) == len(questions)
answers = iter(answers)
text = ''.join(l + '\n' if l.startswith('image') else f'{l} {next(answers)}\n' for l in lines)
Path(golden).write_text(text, newline='\n')
print(len(questions), 'cases', sum(' 0 ' in l[-9:] for l in text.splitlines()), 'accepted')
