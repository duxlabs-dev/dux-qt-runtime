//! The frame of serialized functions, which no mutated input would have right.

use std::sync::LazyLock;

use psychoscript::{CompiledFunctions, FunctionSpec, Resolution, compile_functions};

const CHECKSUM_AT: usize = 16;
const HEADER: usize = 24;

static ANY: LazyLock<Vec<u8>> = LazyLock::new(|| {
    let set: CompiledFunctions =
        compile_functions("T.qml", "1", &[FunctionSpec::expression("a", 0..1)], |_, _| Resolution::Reject).unwrap();
    set.to_bytes()
});

/// The payload of a set of functions.
pub fn payload(set: &[u8]) -> &[u8] {
    &set[HEADER..]
}

/// The payload as a set of functions, with this build's header and the checksum it asks for.
pub fn sealed(payload: &[u8]) -> Vec<u8> {
    let mut bytes = ANY[..HEADER].to_vec();
    bytes[CHECKSUM_AT..].copy_from_slice(&fnv64(payload).to_le_bytes());
    bytes.extend_from_slice(payload);
    bytes
}

fn fnv64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3))
}
