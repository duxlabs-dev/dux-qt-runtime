# Rune accessibility on Linux and macOS

Copied from `crates/rune-a11y` in anomalyco/rune at
`1f4754c25ba25e19569f7c0a393c40ce1882b342`. Keep the upstream MIT
[license](LICENSE) and [third-party notices](THIRD_PARTY_NOTICES.md).

The bridges depend on private tree snapshots, filtering and text navigation.
We keep those shared sources and their tests alongside the bridges for Linux
and macOS. The manifest pins the same Rune dependencies as the workspace.
The crate root omits Windows and Android, and forbids unsafe code everywhere
but on macOS, where only `src/macos` has it: AppKit is reached through FFI.

When updating Rune, refresh those directories and notices, reapply the local
changes below and run the private bus tests in dux-rune.

## Local changes

- Count QML field indices, selections, edits, event lengths and carets in
  UTF-16 units. Preserve scalar indices for hypertext. Report paragraph separators
  for TextEdit and leave the line flags clear unless multiline is set.
- Remove the unused tree callback. Adapt the offset tests, move the upstream
  placeholder fixture from a menu to an empty field where the tree exposes
  it, and remove an unused mut in a tree test.
- The class names of the nodes that hold a long text's lines are public, so
  that dux-rune can give them.

Run `cargo test --manifest-path vendor/rune-a11y/Cargo.toml` for the upstream
suite. See [the bus comparison](../../tests/atspi/compare.py) for the Qt
recording and the nested Wayland run.
