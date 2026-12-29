"""Builds ota_ref.exe with the original OTA boot selection of ESP-IDF, and writes the golden file.

usage: build.py <esp-idf dir> <output dir> <golden file>
"""
import glob, re, subprocess, sys
from pathlib import Path

idf, out, golden, here = Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3], Path(__file__).parent
out.mkdir(parents=True, exist_ok=True)


def function(path, name):
    text = (idf / 'components' / path).read_text(encoding='utf-8')
    return re.search(rf'^(?:static |const |int |bool |uint\w+ |esp_)[^\n;]*\b{name}\([^;]*?\)\n\{{.*?^\}}', text,
                     re.M | re.S).group(0) + '\n'


loader = 'bootloader_support/src/bootloader_common_loader.c'
code = [function(loader, f'bootloader_common_{n}') for n in
        ('ota_select_crc', 'ota_select_invalid', 'ota_select_valid', 'select_otadata', 'get_active_otadata')]
code += [function('app_update/esp_ota_ops.c', n) for n in
         ('read_otadata', 'set_new_state_otadata', 'rewrite_ota_seq', 'compute_ota_seq_for_target_slot',
          'esp_ota_get_app_partition_count', 'esp_rewrite_ota_data', 'find_default_boot_partition',
          'esp_ota_get_boot_partition')]
text = '\n'.join(code).replace('result + otadata_partition->erase_size', '(const char *)result + otadata_partition->erase_size')
(out / 'ota_functions.inc').write_text(text, encoding='utf-8')
vcvars = glob.glob(r'C:\Program Files*\Microsoft Visual Studio\2022\*\VC\Auxiliary\Build\vcvars64.bat')[0]
(out / 'build.bat').write_text(f'@"{vcvars}" >nul && cl /nologo /std:c17 /O2 /W0 /D_CRT_SECURE_NO_WARNINGS /I"{out}" '
                               f'"{here / "ota_ref.c"}" /Fo"{out}\\\\" /Fe"{out / "ota_ref.exe"}"\n')
subprocess.run([str(out / 'build.bat')], shell=True, check=True)
text = subprocess.run([str(out / 'ota_ref.exe')], capture_output=True, text=True, check=True).stdout
Path(golden).write_text(text, newline='\n')
print(len(text.splitlines()), 'cases')
