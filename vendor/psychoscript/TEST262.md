# Script conformance

The last full run passed 30,612 of 48,237 files (63%), in a single mode.
It is not a full ECMAScript certification run.

## Reproduction

Use an external checkout of tc39/test262 at `3bdf15a6e251c469fea90cc613486b84272785a7`.
Run from the workspace with a release build.

```sh
nice -n 10 cargo run -j6 -p psychoscript --release --no-default-features \
  --features test262 --example test262 -- /path/to/test262
```

An optional second argument filters test paths by prefix, e.g. `built-ins/Reflect/`.
Standard output gives area, passes and total as tab-separated columns. Standard error
lists failure categories and paths. No test262 sources are part of this repository.

## Reading the numbers

- Count one run per readable JavaScript file with metadata in `test/language`,
  `test/built-ins` and `test/annexB`, excluding fixtures and files marked as modules.
  The suite includes proposals and features newer than ES2023, including Temporal.
  Intl402, staging and host-defined tests outside these trees are excluded.
- The harness uses QML script mode, sloppy by default. The runner prepends
  a strict directive for `onlyStrict`. It does not run a second strict variant.
- Metadata is read with a simple line parser for inline flags and includes.
  Non-raw files get the crate's test262 assertion helpers and available named harness
  scripts. The runner appends `void 0` to avoid crossing the last expression to Rust.
  Unsupported harness features, missing helpers and compound metadata can affect
  the outcome. Negative tests check parse diagnostics or runtime error prefixes.
  Async success requires a successful `$DONE`.
- A worker runs each file in a fresh VM with a 300 ms engine timeout. A 3 s parent
  watchdog restarts a lost or stalled worker and counts that file as failed.
- Outstanding gaps include proxy invariants, property descriptors and sparse arrays,
  derived constructors, symbol protocols, eval declaration environments, async execution,
  typed arrays, shared memory and cross-realm behavior. Some failures arise from the
  harness itself. Results include these failures.
