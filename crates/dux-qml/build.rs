//! Names the version of everything that decides what a source compiles to, so that no change to it can leave stale
//! units in a cache, and nobody has to remember to raise a number.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;

fn hash(path: &Path, hasher: &mut DefaultHasher) {
    if path.is_dir() {
        let mut entries: Vec<_> = path.read_dir().unwrap().map(|e| e.unwrap().path()).collect();
        entries.sort();
        entries.iter().for_each(|e| hash(e, hasher));
    } else {
        path.file_name().hash(hasher);
        std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display())).hash(hasher);
    }
}

fn main() {
    let mut hasher = DefaultHasher::new();
    cfg!(feature = "profile-qml").hash(&mut hasher);
    for path in ["src", "build.rs", "../../vendor/psychoscript/src", "../../vendor/psychoscript/Cargo.toml"] {
        println!("cargo::rerun-if-changed={path}");
        hash(Path::new(path), &mut hasher);
    }
    // Of the other crates only the parser matters.
    println!("cargo::rerun-if-changed=../../Cargo.lock");
    let lock = std::fs::read_to_string("../../Cargo.lock").unwrap();
    lock.split("[[package]]").filter(|p| p.contains("name = \"oxc_")).for_each(|p| p.hash(&mut hasher));
    println!("cargo::rustc-env=DUX_QML_VERSION={:016x}", hasher.finish());
}
