//! Any bytes convert to a shader, or don't. So does any payload of a pack, which few inputs would decompress to.
#![no_main]

use std::io::Write;
use std::panic::{catch_unwind, set_hook, take_hook};

use flate2::{Compression, write::ZlibEncoder};
use libfuzzer_sys::fuzz_target;

fn pack(payload: &[u8]) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new((payload.len() as u32).to_be_bytes().to_vec(), Compression::fast());
    encoder.write_all(payload).unwrap();
    encoder.finish().unwrap()
}

/// naga panics on some malformed SPIR-V, which `dux_qsb::load` turns into an error.
fn forgive_naga() {
    let abort = take_hook();
    set_hook(Box::new(move |info| {
        if !info.location().is_some_and(|at| at.file().contains("/naga-")) {
            abort(info);
        }
    }));
}

fuzz_target!(init: forgive_naga(), |data: &[u8]| {
    let Some((&kind, data)) = data.split_first() else { return };
    let packed;
    let shader = if kind & 2 == 0 {
        data
    } else {
        packed = pack(data);
        &packed
    };
    let (vertex, fragment) = if kind & 1 == 0 { (None, Some(shader)) } else { (Some(shader), None) };
    _ = catch_unwind(|| dux_qsb::convert(vertex, fragment));
});
