//! Compiles the original Lua 5.5.0 C sources, with the settings of the
//! `espressif/lua` component. The only C in the firmware apart from vendor blobs.
use std::path::Path;

fn main() {
    let target = std::env::var("TARGET").unwrap();
    let mut build = cc::Build::new();
    if target.starts_with("xtensa") {
        // The linker of this target is the same GCC, so it is always there.
        if std::env::var_os("PM_LUA_CC").is_none() {
            build.compiler("xtensa-esp32s3-elf-gcc").archiver("xtensa-esp32s3-elf-ar");
        }
        build.pic(false).flag("-mlongcalls").flag("-mtext-section-literals");
    } else if target.contains("msvc") {
        // Not a CE build: it only stops luaconf.h from choosing the C89 variant,
        // which formats numbers differently.
        build.define("_WIN32_WCE", None).define("_CRT_SECURE_NO_WARNINGS", None);
    }
    build.std("c11").opt_level(2).warnings(false).define("LUA_32BITS", "1").include("vendor").include("c");
    if target.contains("msvc") {
        build.flag("/FIpm_libc.h");
    } else {
        build.flag("-ffunction-sections").flag("-fdata-sections").flag("-include").flag("pm_libc.h");
    }
    let mut files: Vec<_> = Path::new("vendor").read_dir().unwrap().map(|f| f.unwrap().path()).collect();
    files.sort();
    files.retain(|f| f.extension().is_some_and(|e| e == "c"));
    build.files(files).file("c/shim.c").compile("pm_lua");
    println!("cargo:rerun-if-changed=vendor");
    println!("cargo:rerun-if-changed=c");
}
