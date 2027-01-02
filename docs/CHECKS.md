# Testing

Run `prek install` once. Each commit then checks formatting, and runs Clippy on
the crates it changes. With `cargo-deny` and `cargo-machete` installed, it checks
dependencies too.

For a change in one crate, run its tests and Clippy. For example, from the
workspace root run

```sh
cargo test --locked -p dux-engine
cargo clippy --locked -p dux-engine --all-targets -- -D warnings
```

`cargo xtask check` runs formatting, linting, dependency checks and workspace
tests. Install `cargo-deny` and `cargo-machete` on Linux. If available,
`cargo-nextest` runs tests with the timeouts in `.config/nextest.toml`.
Set `DUX_JOBS` to limit parallelism.

## QML behavior

```sh
cargo run --locked -p dux-conformance -- quick/anchor_center_bottom
cargo xtask conformance
```

The first command runs one case. The second compares the full corpus with
recorded Qt output using two default fonts. See the [recorder instructions](../tests/conformance)
to add a case. Known differences are listed in [known.txt](../tests/conformance/known.txt)
and [known.macos.txt](../tests/conformance/known.macos.txt).

For an application's Qt Quick tests, run
`dux-qt-runtime test -input path/to/tests`. The runner accepts a directory
of `tst_*.qml` files or one file and runs without a display.

## Integration

`cargo xtask merged` also exercises native features, release builds, generated
programs and cross-platform lint checks. Logs go to `target/log`.
For interactive regressions, see the [Wayland tests](../tests/walks),
[scroll replay](../tests/perf/scroll) and [lifetime checks](../tests/soak).

Run `cargo xtask` for the full list of checks, including fuzzing, sanitizers
and Miri.

GitHub runs the hooks, Clippy, the tests and the conformance corpus for each push
and pull request. Each push also runs AddressSanitizer and the next part of the
tests in Miri. Run ThreadSanitizer and fuzzing yourself.
