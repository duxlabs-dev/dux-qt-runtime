//! Any bytes are a unit, a set of functions, or refused.
#![no_main]

use std::sync::Arc;

use dux_fuzz::bytecode;
use dux_qml::unit::Unit;
use libfuzzer_sys::fuzz_target;
use psychoscript::CompiledFunctions;
use xxhash_rust::xxh3::{Xxh3, xxh3_64};

fn package(bytes: &[u8]) {
    const LOGICAL: &str = "file:///A.qml";
    const INSTALLED: &str = "file:///new/A.qml";
    _ = dux_qml::cache::unpack(Arc::new(bytes.to_vec()), LOGICAL, INSTALLED, 0, 0);
    // Also get past the checksum with mutations of the payload, including its original URL.
    let mut key = Xxh3::new();
    key.update(dux_qml::cache::VERSION.as_bytes());
    key.update(&(LOGICAL.len() as u64).to_le_bytes());
    key.update(LOGICAL.as_bytes());
    let mut entry = b"dux-qml4".to_vec();
    entry.extend(key.digest128().to_le_bytes());
    entry.extend(xxh3_64(bytes).to_le_bytes());
    entry.extend(bytes);
    let sealed = dux_qml::cache::unpack(Arc::new(entry), LOGICAL, INSTALLED, key.digest128(), xxh3_64(bytes));
    if let Some(unit) = sealed {
        assert_eq!(unit.head().unwrap().url, INSTALLED);
        _ = CompiledFunctions::from_shared_bytes_at(&unit.code(), INSTALLED);
    }
}

fuzz_target!(|data: &[u8]| {
    let Some((&kind, data)) = data.split_first() else { return };
    if kind % 2 == 0 {
        package(data);
        if let Some(unit) = Unit::open(Arc::new(data.to_vec()), 0) {
            let checked = unit.check_programs().is_some();
            _ = unit.head();
            _ = unit.components();
            // One further than there are, too.
            for i in 0..=unit.object_count() as u32 {
                _ = unit.place(i);
            }
            for i in 0..=unit.function_count() as u32 {
                _ = (
                    unit.ops(i).map(|ops| {
                        let mut buffer = vec![dux_qml::unit::Op::Return; ops.len()];
                        let read = ops.read(&mut buffer);
                        let count = ops.iter().count();
                        assert!(!checked || read.is_some() && count == ops.len());
                        _ = ops.next::<3>(usize::MAX);
                        ops.len()
                    }),
                    unit.native(i),
                    unit.free_of(i),
                );
            }
            _ = unit.code();
            let tree = unit.tree();
            if checked {
                _ = tree.map(|t| Unit::from(&t));
            }
        }
        return;
    }
    _ = CompiledFunctions::from_bytes(data);
    let mut sealed = bytecode::sealed(data);
    if let Ok(functions) = CompiledFunctions::from_bytes(&sealed) {
        functions.to_bytes();
    }
    sealed[..4].copy_from_slice(b"PSFZ");
    _ = CompiledFunctions::from_bytes(&sealed);
});
