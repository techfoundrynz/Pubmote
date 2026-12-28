fn main() {
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    println!("cargo:rustc-link-arg-bins=-T{dir}/pubmote.x");
    println!("cargo:rerun-if-changed=pubmote.x");
}
