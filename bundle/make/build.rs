//! files/, what a bundle's archive has of its own, as a table of paths, st_modes and bytes (a link's target).
use std::path::Path;
use std::{env, fs};

fn main() {
    let (dir, out) = (env::var("CARGO_MANIFEST_DIR").unwrap(), env::var("OUT_DIR").unwrap());
    fs::write(Path::new(&out).join("files.rs"), psboot_build::table(&Path::new(&dir).join("files"))).unwrap();
    println!("cargo:rerun-if-changed=files");
}
