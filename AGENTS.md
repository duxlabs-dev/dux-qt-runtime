# Dux Qt Runtime

A Qt-less runtime for Quickshell configs. The CLI and shared library start in
`crates/dux-qt-runtime`. See [the crate map](docs/ARCHITECTURE.md) before moving code.

- Keep QML semantics in `dux-engine`, items in `dux-quick` and platform rendering in `dux-rune`. Pass display lists through `dux-scene`.
- Match Qt 6 and Quickshell behavior. Reproduce differences with a small QML case and add a regression test. Report unknown imports, types and properties with file, line and column.
- Keep the C ABI and CLI compatible with existing launchers. Check idle wakeups and retained memory when changing the event loop or reload path.
- Use Rust. Avoid dependencies that build C or C++. Isolate unavoidable system FFI and document each unsafe block with `// SAFETY:`.
- LGPL-3.0-only. Credit ports from dux-qt-runtime in the file. Never copy Qt sources or GPL-only code.
- Run `cargo fmt -p <crate>`, `cargo clippy -p <crate> --all-targets -- -D warnings` and `cargo test -p <crate>`. Leave vendor formatting alone.
- Use Conventional Commits. Only commit, push or open a PR when asked.
