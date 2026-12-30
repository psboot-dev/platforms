//! uboot-shim in the program: $UBOOT_SHIM, uefi/build.sh's; none without it, as for the tests.
use std::path::Path;
use std::{env, fs};

fn main() {
    println!("cargo:rerun-if-env-changed=UBOOT_SHIM");
    let to = Path::new(&env::var("OUT_DIR").unwrap()).join("uboot-shim");
    let shim = env::var("UBOOT_SHIM").unwrap_or_default();
    if shim.is_empty() {
        return fs::write(to, "").unwrap();
    }
    println!("cargo:rerun-if-changed={shim}");
    fs::copy(&shim, to).unwrap_or_else(|e| panic!("UBOOT_SHIM={shim}: {e}"));
}
