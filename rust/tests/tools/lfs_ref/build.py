"""Builds lfs_ref.exe from the original littlefs C sources with MSVC.

usage: build.py <littlefs dir, e.g. managed_components/joltwallet__littlefs/src/littlefs> <output dir>
"""
import glob, subprocess, sys
from pathlib import Path

lfs, out, here = Path(sys.argv[1]), Path(sys.argv[2]), Path(__file__).parent
out.mkdir(parents=True, exist_ok=True)
vcvars = glob.glob(r'C:\Program Files*\Microsoft Visual Studio\2022\*\VC\Auxiliary\Build\vcvars64.bat')[0]
command = (f'"{vcvars}" >nul && cl /nologo /std:c17 /O2 /W0 /D_CRT_SECURE_NO_WARNINGS /DLFS_NO_DEBUG /DLFS_NO_WARN '
           f'/DLFS_NO_ERROR /DLFS_NO_INTRINSICS /FI"{here / "assert_hook.h"}" /I"{lfs}" "{here / "lfs_ref.c"}" '
           f'"{lfs / "lfs.c"}" "{lfs / "lfs_util.c"}" /Fo"{out}\\\\" /Fe"{out / "lfs_ref.exe"}"')
(out / 'build.bat').write_text('@' + command + '\n')
sys.exit(subprocess.run([str(out / 'build.bat')], shell=True).returncode)
