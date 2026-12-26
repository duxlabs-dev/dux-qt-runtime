//! Any text compiles to a unit or to errors, and the unit survives the cache.
#![no_main]

use dux_qml::unit::Unit;
use libfuzzer_sys::fuzz_target;
use psychoscript::CompiledFunctions;

fuzz_target!(|source: &str| {
    for url in ["T.qml", "T.js"] {
        let scanned = dux_qml::Scan::new(url, source.into()).load(None);
        let unit = match dux_qml::compile(url, source) {
            Ok(unit) => unit,
            Err(errors) => {
                assert_eq!(errors, scanned.unwrap_err());
                continue;
            }
        };
        assert!(unit.bytes() == scanned.unwrap().bytes());
        // Encoded again rather than compared: NaN isn't itself.
        let tree = unit.tree().expect("a unit can be read");
        assert!(Unit::from(&tree) == unit);
        let functions = CompiledFunctions::from_bytes(&unit.code()).expect("a unit's bytecode loads");
        assert_eq!(functions.len(), tree.functions.len());
    }
});
