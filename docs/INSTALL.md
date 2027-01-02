# Linux installation

Run these commands from the repository root with rustup and a system linker
installed. Graphical configs need a Vulkan driver and either Wayland or X11.
For X11, install libxcb and libxkbcommon-x11. Layer surfaces and session
locks require Wayland. [Sandboxed workers](SANDBOX.md), which DMS runs
plugins in, need bubblewrap 0.9 or later.

## CLI

```sh
cargo install --locked --path crates/dux-qt-runtime
dux-qt-runtime -p examples/clock
```

Cargo normally installs binaries in `~/.cargo/bin`. Make sure it's on your
`PATH`. You can keep using `qs` for the upstream Quickshell executable.

## Shared library

```sh
prefix="$HOME/.local/opt/dux-qt-runtime"
cargo xtask install --prefix "$prefix"
"$prefix/bin/dux-qt-runtime" -p examples/clock
```

The prefix contains the CLI, `include/dux-qt-runtime/dux_qt_runtime.h`,
the library in `lib/dux-qt-runtime` and the license texts in
`share/dux-qt-runtime`. The library has its own directory so you can
install it alongside another build.

To get the compiler and linker flags for a host app, run

```sh
PKG_CONFIG_PATH="$prefix/lib/pkgconfig" pkg-config --cflags --libs dux-qt-runtime
```

The host needs to find `libdux-qt-runtime.so.0` at runtime. Set its
runpath to the library directory or set `LD_LIBRARY_PATH` for that process.

Add `--pgo` to the install command for a trained build after running
`rustup component add llvm-tools`. On Linux with LLD and glibc 2.36 or newer,
`--pack-relocations` reduces the relocation data read at startup.

## Nix

On x86_64-linux or aarch64-linux, run `nix build .#dux-qt-runtime`.
The flake provides `dux-qt-runtime` through `overlays.default`.

## Try it with DMS

DMS looks for the runtime next to its executable unless it has one embedded.
To test the Cargo build without touching the installed shell, copy both
artifacts into a temporary directory. Use the same prefix as above.

```sh
trial=$(mktemp -d)
cp "$(command -v dms)" "$trial/dms"
cp "$prefix/lib/dux-qt-runtime/libdux-qt-runtime.so.0" "$trial/"
DMS_LOG_LEVEL=info "$trial/dms" qs --version
```

If the log shows the library in `$trial`, run `"$trial/dms" run` in a fresh
Wayland session. Both copies use the same settings. Start your usual
`dms` to switch back.

For a DMS build with the runtime embedded, or to test a separate QML
checkout, use the launcher installed by `cargo xtask install`.

```sh
"$prefix/bin/dux-rune-try" dms ~/src/dux-shell/quickshell
```

The launcher also accepts `dfiles` and `dcal`. Supply the corresponding QML
directory, including its submodules. Use a separate Wayland session for DMS.
The launcher copies the app configuration, starts a private session bus and
uses temporary state and cache directories. Only run trusted QML. Commands
and absolute paths can still affect the rest of the system.

## Ship compiled QML

Use the prefix from the shared library install. Set `qml` to the directory
containing `shell.qml` and any local imports. Keep the sources. The output folder must
be empty or absent.

```sh
qml="$HOME/src/mybar"
package="$prefix/share/mybar-qml-cache"
"$prefix/bin/dux-qt-runtime" --compile "$qml" -o "$package"
```

By default compilation checks the root and its imports. Add `--verbose`
immediately after `--compile` to see skipped JavaScript files and failed
optional checks of sibling QML files. Use `--strict` there to report those
failures and exit with status 1 before writing the manifest. Use an empty
output folder for each attempt.

Alternatively, set the same paths and install and compile in one command.

```sh
cargo xtask install --prefix "$prefix" --compile "$qml" -o "$package"
```

For Nix use `rune.lib.compileQml { inherit pkgs; config = ./quickshell; }` from the Rune flake.
Pass `runtime` too when using a different build. Set `DUX_QML_PACKAGE` to the
absolute output path in the environment of the runtime or the host loading
its library. The preview script `dux-rune-try` clears that variable.
Treat the package as executable code.
Use only a trusted package, with the same ownership and permissions as the app.
The runtime reads it in place, checks against the installed sources and falls back
to compiling individual files when needed. It ignores packages built by another version.
