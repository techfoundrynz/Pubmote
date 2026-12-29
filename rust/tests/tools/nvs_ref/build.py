"""Builds nvs_ref.exe from the original ESP-IDF NVS sources with MSVC.

usage: build.py <esp-idf dir> <output dir> [--fixed]
--fixed builds the library with the one correction that the Rust code has too, for generate.py.
"""
import glob, os, re, subprocess, sys
from pathlib import Path

idf, out = Path(sys.argv[1]), Path(sys.argv[2])
here = Path(__file__).parent
src = out / 'src'
src.mkdir(parents=True, exist_ok=True)
nvs = idf / 'components/nvs_flash'
names = ['nvs_api', 'nvs_cxx_api', 'nvs_handle_locked', 'nvs_handle_simple', 'nvs_item_hash_list', 'nvs_page',
         'nvs_pagemanager', 'nvs_partition', 'nvs_partition_lookup', 'nvs_partition_manager', 'nvs_platform',
         'nvs_storage', 'nvs_types']
for path in [*(nvs / 'src').glob('*.[ch]pp'), *(nvs / 'src').glob('*.h'), *(nvs / 'include').glob('*.h*'),
             *(nvs / 'private_include').glob('nvs_*.h')]:
    text = path.read_text(encoding='utf-8')
    if path.name == 'nvs_page.cpp':
        # cmpItem reads this variable uninitialized for an empty blob. Give it a fixed value, so results repeat.
        assert 'uint32_t accumulatedCRC32;' in text
        text = text.replace('uint32_t accumulatedCRC32;', 'uint32_t accumulatedCRC32 = 0;')
        if '--fixed' in sys.argv:
            # After a power loss the data of the old blob is no copy of the new data. See CPP_BUGS.md.
            old = 'findItem(item.nsIndex, item.datatype, item.key, findItemIndex, dupItem)'
            assert text.count(old) == 1
            text = text.replace(old, old[:-1] + ', item.chunkIndex)')
    (src / path.name).write_text(text, encoding='utf-8')
vcvars = glob.glob(r'C:\Program Files*\Microsoft Visual Studio\2022\*\VC\Auxiliary\Build\vcvars64.bat')[0]
files = ' '.join(f'"{src / (n + ".cpp")}"' for n in names)
command = (f'"{vcvars}" >nul && cl /nologo /EHsc /std:c++20 /O2 /W0 /utf-8 /DLINUX_TARGET /DNO_DEBUG_STORAGE '
           f'/D_CRT_SECURE_NO_WARNINGS /FI"{here / "stubs/compat.h"}" /I"{here / "stubs"}" /I"{src}" '
           f'"{here / "nvs_ref.cpp"}" {files} /Fo"{out}\\\\" /Fe"{out / "nvs_ref.exe"}"')
(out / 'build.bat').write_text('@' + command + '\n')
sys.exit(subprocess.run([str(out / 'build.bat')], shell=True).returncode)
