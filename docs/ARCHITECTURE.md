# Runtime architecture

`dux-qt-runtime` owns the CLI and the shared library. Both use the same
config loader, instance IPC and event loop. The entry point for hosts is
[`dqr_main`](../include/dux-qt-runtime/dux_qt_runtime.h).

## Crates

```
dux-qt-runtime   rlib, cdylib and binary: C API, command line, launch, reload, instance IPC
 ├─ dux-shell      Quickshell, Quickshell.Io, .Widgets, .Wayland, .Sandbox and the service modules, as QML types
 │   ├─ dux-services   the services themselves, without QML: D-Bus, PipeWire, PAM, compositor IPC
 │   └─ dux-sandbox    sandboxed workers, without QML: bubblewrap, messages, a private Wayland server (Linux)
 ├─ dux-test       QtTest: TestCase, SignalSpy and what `dux-qt-runtime test` prints
 ├─ dux-controls   QtQuick.Templates, .Controls, .Layouts and Qt.labs.platform
 ├─ dux-qt-labs    QtCore and the other Qt.labs modules
 ├─ dux-pdf        QtQuick.Pdf (default feature pdf)
 ├─ dux-multimedia QtMultimedia (default feature multimedia)
 ├─ dux-quick      QtQuick: items, text, input, animations, views, shapes, effects → display lists
 │   └─ dux-qsb       Qt's compiled shaders → WGSL
 ├─ dux-engine     objects, properties, signals, bindings, components, contexts, timers, the JS bridge
 │   ├─ dux-qml       parser, compiler, unit cache
 │   └─ psychoscript  the JS engine (vendored, changed)
 ├─ dux-native-derive   optional macros for properties, signals, methods and list models
 ├─ dux-native     optional hosted Rune trees over dux-rune and dux-scene
 ├─ dux-rune       draws display lists and implements windows, text and the desktop with Rune
 └─ dux-scene      what dux-quick and dux-rune agree on
```

The tree shows crate dependencies. The engine can evaluate bindings without a window.
Quick items produce display lists in `dux-scene`. The renderer consumes those
lists without calling back into QML. Only the runtime connects the two sides.

## Loading and reload

`dux-qml` parses each document and compiles it to a unit. The engine resolves
imports, creates objects and evaluates bindings. A binding records the properties
it reads so a write can invalidate just the affected work. See
[writing a type](WRITING_TYPES.md) for slot access, change notifications and
object lifetime.

Keep a working generation alive until its replacement loads successfully.
On reload, platform windows can survive their QML objects. Keep references to
items, timers and input handlers scoped to the generation that created them.

## Native views

The optional `native` feature lets a QML item host a Rust view and a Rust view
host QML content. Both share a window, device and event loop. The
[examples](../examples/native) cover registration, rendering and input.

## Tools

- `dux-conformance` compares QML behavior with [recordings from Qt](../tests/conformance).
- `xtask` runs [checks](CHECKS.md), installs the [Linux library](INSTALL.md) and builds [archives](ARCHIVE.md).
- `dux-mac-app` starts the daemon and loads the UI in [macOS bundles](MACOS_APP.md).
