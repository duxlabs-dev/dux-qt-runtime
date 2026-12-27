//! Shared host for transcript and pixel comparisons.
pub mod desktop;
pub mod files;
pub mod generate;
use std::path::{Path, PathBuf};
pub fn root() -> PathBuf {
    let here = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/conformance");
    let real = here.canonicalize().expect("the cases are in the repository");
    // Windows puts this ahead, which no address of a file can have.
    real.to_str().and_then(|p| p.strip_prefix(r"\\?\")).map(PathBuf::from).unwrap_or(real)
}
