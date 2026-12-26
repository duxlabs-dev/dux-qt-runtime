//! What the fuzz targets and their seeds share.

pub mod bytecode;
#[path = "../../crates/dux-qml/tests/expressions/mod.rs"]
pub mod expressions;

use psychoscript::Limits;

pub fn limits() -> Limits {
    Limits {
        timeout_ms: Some(200),
        max_heap_bytes: Some(64 << 20),
        max_output_bytes: Some(1 << 16),
        ..Limits::default()
    }
}
