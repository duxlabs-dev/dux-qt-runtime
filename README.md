# Dux Qt Runtime (dux-qt-runtime)

![A QML clock running below its source code beside a file browser](docs/screenshots/qt-runtime.png)

A Qt-less runtime built with Rune and Psychoscript that can run Quickshell/QtQuick configurations without QT.

## Install

### Dependencies

Install rustup and a system linker. On Linux you'll need a Vulkan driver and Wayland or X11. Panels and session locks need Wayland, and [sandboxed workers](docs/SANDBOX.md) need bubblewrap. Run the commands below from the repo root.

### Shared library for Dux apps

Dux apps load `libdux-qt-runtime.so.0` on Linux. This installs the library and the CLI together.

```sh
prefix="$HOME/.local/opt/dux-qt-runtime"
cargo xtask install --prefix "$prefix"
```

The library goes in `$prefix/lib/dux-qt-runtime` and the CLI in `$prefix/bin`. To try it with DMS without replacing your system copy, put the library next to a copy of `dms`.

```sh
trial=$(mktemp -d)
cp "$(command -v dms)" "$trial/dms"
cp "$prefix/lib/dux-qt-runtime/libdux-qt-runtime.so.0" "$trial/"
DMS_LOG_LEVEL=info "$trial/dms" qs --version
```

Check the log for the library path in `$trial`. If your build embeds the runtime, see [Try it with DMS](docs/INSTALL.md#try-it-with-dms). On macOS, follow the [app bundle instructions](docs/MACOS_APP.md).

### CLI only

If you just want to run a Quickshell config, install the CLI with Cargo.

```sh
cargo install --locked --path crates/dux-qt-runtime
```

Cargo normally puts `dux-qt-runtime` in `~/.cargo/bin`.

## Usage

### CLI

Try the clock from the screenshot. If you installed the shared library, use `"$prefix/bin/dux-qt-runtime"` for the command below.

```sh
dux-qt-runtime -p examples/clock
```

Change `hh:mm:ss` to `hh:mm` in [shell.qml](examples/clock/shell.qml) and save. You should see the clock update without restarting it. To try your own config, pass the path to its directory or use `-c` with its Quickshell config name.

### Mixing QML and Rust

The bookshelf example needs a Wayland session with layer shell support.

```sh
cargo run --locked -p dux-qt-runtime --features native --example shelf
```

Type in the bar to filter the books. The bar is Rust, the search field and shelf are QML. Both read [Library.qml](examples/native/shelf/Library.qml).

[Native examples](examples/native) · [C API](include/dux-qt-runtime/dux_qt_runtime.h) · [Crate map](docs/ARCHITECTURE.md) · [Known differences](tests/conformance/known.txt)

## Contributing

If something behaves differently in Qt or Quickshell, [open an issue](https://github.com/duxlabs-dev/dux-qt-runtime/issues) with a small QML file that reproduces it. PRs are welcome. Run the [checks](docs/CHECKS.md) for the crate you changed.

## License

[LGPL-3.0-only](LICENSE) · Dux changes copyright © 2027 Dux Labs and contributors. Quickshell by outfoxxed and contributors. See also [LICENSE-GPL](LICENSE-GPL).
