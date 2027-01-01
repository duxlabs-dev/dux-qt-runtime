# dux-qt-runtime

A Qt-less runtime for [Quickshell](https://quickshell.org/) written in Rust.
Run your existing `shell.qml` from the command line or load the runtime as
a shared library in your app.

You still write `import QtQuick` and `import Quickshell`. The runtime
implements those types and uses [Rune](https://github.com/anomalyco/rune)
for rendering. You don't need Qt, Quickshell or any Dux apps installed.

[Status](#status) · [Build](#build) · [Run a config](#run-a-config) · [Install](#install) · [Embedding](#embedding) · [Crates](#crates) · [Tests](#tests)

## Status

This is a beta. Most testing so far has been on Linux with DMS. If your
config behaves differently in Quickshell, please open an issue with a
small `shell.qml` that reproduces it, your OS and your compositor.

The [Qt tests](tests/conformance) cover individual QML features. Two
[known differences](tests/conformance/known.txt) are intentional. The
JavaScript engine accepts async functions and object spread where Qt
rejects them.

## Build

Install rustup and a system linker. Cargo picks up the Rust version from
[rust-toolchain.toml](rust-toolchain.toml). On Linux you'll need a Vulkan driver. App windows use
Wayland when available and fall back to X11. Set `QT_QPA_PLATFORM=xcb`
to force X11. Panels and session locks still need Wayland. X11 accepts
drops and supports dragging within a window. Dragging out to another
window is still missing.

```sh
cargo build --release --locked -p dux-qt-runtime
```

## Run a config

From the repo root, try the [clock](examples/clock/shell.qml).

```sh
./target/release/dux-qt-runtime -p examples/clock
```

Change `hh:mm:ss` to `hh:mm` and save. The clock reloads on its own.

For your own project, pass a QML file or a directory containing `shell.qml`.
If you normally run `qs -c mybar`, use the same config name here.

```sh
./target/release/dux-qt-runtime -p ~/src/mybar/shell.qml
./target/release/dux-qt-runtime -c mybar
```

With no arguments the runtime looks for your default Quickshell config.
See `--help` for config lookup, IPC and logging.

## Install

To install just the CLI in Cargo's bin directory, run

```sh
cargo install --locked --path crates/dux-qt-runtime
```

For the Linux shared library, header and CLI together, use
`cargo xtask install --prefix "$HOME/.local"`. See [Linux installation](docs/INSTALL.md)
for Nix, packaging and [testing with DMS](docs/INSTALL.md#try-it-with-dms).
For macOS see [app bundles](docs/MACOS_APP.md).

## Embedding

The [C API](include/dux-qt-runtime/dux_qt_runtime.h) takes the same arguments
as the standalone binary. Call `dqr_main(argc, argv)` once on the main thread,
including `argv[0]`, and return its exit status.

Rust apps can also [put Rune views in QML](examples/native) and
[register their own QML types](docs/WRITING_TYPES.md).

## Crates

| Crate | What's in it |
| --- | --- |
| [dux-qt-runtime](crates/dux-qt-runtime) | The binary and shared library. Loads configs, watches files and handles reloads. |
| [dux-qml](crates/dux-qml) | QML parser, compiler and on-disk cache. |
| [dux-engine](crates/dux-engine) | Objects, properties, bindings, signals and the JavaScript bridge. |
| [psychoscript](vendor/psychoscript) | The JavaScript engine used by QML expressions and scripts. |
| [dux-quick](crates/dux-quick) | Qt Quick items, views, text, animations and input. |
| [dux-controls](crates/dux-controls) | Controls, templates and layouts. |
| [dux-qt-labs](crates/dux-qt-labs) | QtCore and Qt.labs types for settings, folders and models. |
| [dux-shell](crates/dux-shell) | The Quickshell imports, including panels, popups, I/O and services. |
| [dux-services](crates/dux-services) | Instance IPC, desktop services, D-Bus and compositor protocols. |
| [dux-sandbox](crates/dux-sandbox) | Processes that run sandboxed QML, and the shell's side of them. Linux only. |
| [dux-scene](crates/dux-scene) | Display lists and the types shared by Quick and the renderer. |
| [dux-rune](crates/dux-rune) | Windows, rendering, fonts and platform input. |
| [dux-qsb](crates/dux-qsb) | Converts Qt shader packs to WGSL. |
| [dux-multimedia](crates/dux-multimedia) | Audio and video playback. |
| [dux-pdf](crates/dux-pdf) | PDF documents, page models and rendering. |
| [dux-native](crates/dux-native) | Hosts Rune views inside an existing window. |
| [dux-native-derive](crates/dux-native-derive) | Derive macros for exposing Rust types and models to QML. |
| [dux-mac-app](crates/dux-mac-app) | The macOS app launcher and its integration with the Dock and Finder. |
| [dux-test](crates/dux-test) | QtTest types and the QML test runner. |
| [dux-conformance](crates/dux-conformance) | Runs QML cases against results recorded from Qt. |
| [xtask](xtask) | Build, packaging and test commands. |

## Tests

For an app's QML tests, point the runner at a directory of `tst_*.qml`
files. It runs without a display.

```sh
./target/release/dux-qt-runtime test -input path/to/tests
```

For the runtime itself, run

```sh
cargo xtask check
cargo xtask conformance
```

See [checks](docs/CHECKS.md) for dependencies and [the test cases](tests/conformance)
for how to record results from Qt.

## License

[LGPL-3.0-only](LICENSE). Includes code ported from Quickshell by outfoxxed.
