//! Any program ends in a value or a diagnostic, within its limits.
#![no_main]

use std::sync::LazyLock;

use libfuzzer_sys::fuzz_target;
use psychoscript::{HostFunction, HostValue, Runtime};

static RUNTIME: LazyLock<Runtime> = LazyLock::new(|| {
    Runtime::make().limits(dux_fuzz::limits()).globals(|_| {
        [
            ("echo", HostValue::Function(HostFunction::new(|args, _| args.into_iter().next().unwrap_or_default()))),
            (
                "later",
                HostValue::Function(HostFunction::new_async(|args, _| async move {
                    Ok(args.into_iter().next().unwrap_or_default())
                })),
            ),
        ]
    })
});

fuzz_target!(|source: &str| {
    _ = RUNTIME.execute(source);
});
