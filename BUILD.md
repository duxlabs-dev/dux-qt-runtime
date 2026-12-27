# Build instructions
Instructions for building from source and for distro packagers.

dux-qt-runtime is the quickshell runtime built as a shared library. There is no
executable: consumers link `libdux-qt-runtime.so` and call `dqr_main()` from
`dux_qt_runtime.h`. Go consumers use `#cgo pkg-config: dux-qt-runtime`.

## What gets installed
`cmake --install` writes exactly these files, nothing else:

- `<libdir>/libdux-qt-runtime.so.<version>`, plus the `.so.0` and `.so` symlinks
- `<libdir>/pkgconfig/dux-qt-runtime.pc`
- `<prefix>/include/dux-qt-runtime/dux_qt_runtime.h`
- `<datadir>/dux-qt-runtime/qml/`, the `Quickshell` modules' `qmldir`, `.qmltypes`
  and `.qml` files (pkg-config variable `qmldir`)

QML modules are compiled into the library, so the files under `qml/` are type
information for qmllint and qmlls only, and are never loaded at runtime. They
let a config lint without upstream quickshell installed; the `tooling`
subcommand (`dms qs tooling -p <config>`) writes the `.qmlls.ini` that points
at them. The library looks for them next to itself, so a relocated prefix still
works; dev and `QTRUNTIME=1` builds use the build tree's `qml_modules` instead. A
`.dux-qt-runtime` marker file identifies the directory. Ship them in the runtime
package. No desktop or icon files land on
disk. Drop any `INSTALL_QML_PREFIX` or `INSTALL_QMLDIR` flags carried over from
a quickshell recipe, they no longer do anything.

Split packages as runtime (`.so.0`, `.so.<version>`)
and dev (`.so` symlink, `.pc`, header). Maintained recipes for Arch, Fedora,
openSUSE, Debian, Ubuntu and Void live in
[dux-repo](https://github.com/duxlabs-dev/dux-repo), Nix uses `default.nix`.

## Packaging
Set `-DDISTRIBUTOR="your distribution platform"` so bug reports identify the
package, for example `AUR (dux-qt-runtime-git)` or `Fedora COPR (dux-qt-runtime)`.
Pass `-DGIT_REVISION=<commit or tag>` when building from a tarball, otherwise
cmake asks `git rev-parse HEAD`.

Set `-DCMAKE_INSTALL_LIBDIR` explicitly (`lib`, `lib64`, or the multiarch
triplet dir); the `.pc` file is generated from it.

### Renamed from dux-qt-base
The library was called `libdux-qt-base` with `dqb_*` symbols. The runtime
package should provide and replace `dux-qt-base`, and the dev package
`dux-qt-base-devel` (or `-dev`).

`CRASH_HANDLER` is on by default on Linux and needs `cpptrace`. Package it
with the crash handler wherever the distribution has cpptrace, and pass
`-DCRASH_HANDLER=OFF` where it does not. The upstream `USE_JEMALLOC` option
defaults to `OFF` and no packaging enables it. `BUILD_EXECUTABLE` is a
dev-only option, keep it off.

## Releasing
The version lives only in `project(... VERSION ...)` in `CMakeLists.txt`. Bump
it, commit, then push a matching `v<version>` tag. The release workflow refuses
a tag that does not match, and dux-repo picks the release up from there.

## Dependencies
Base dependencies, names vary by distro:

- `cmake`, `ninja`, `pkg-config` (build-time)
- `qt6base`, `qt6declarative`, `qt6wayland`
- `qtshadertools`, `spirv-tools` (build-time)
- `cli11` (header-only, build-time)
- `libdrm`, `libxkbcommon`

Quickshell relies on private Qt APIs and **MUST** be rebuilt against each Qt
release or crashes via ABI mismatches will occur. Private headers are needed for
`qt6base`, `qt6declarative`, and `qt6wayland`; on Qt >= 6.9 cmake looks them up
as the `QuickPrivate` and `WaylandClientPrivate` components, so install the
distro's private-devel packages where they are split out.

At least Qt 6.8 is required. `qt6svg` is recommended at runtime, otherwise svg
images and icons will not load.

All features are enabled by default and some have their own dependencies.

### Crash Handler
Saves a stack trace and the log when the runtime crashes, and shows a window
that points to the issue tracker.

To disable: `-DCRASH_HANDLER=OFF`

Dependencies: `cpptrace`, built with libunwind
(`CPPTRACE_UNWIND_WITH_LIBUNWIND`). `-DVENDOR_CPPTRACE=ON` fetches and builds
it instead.

### Unix Sockets
Unix socket clients and servers for IPC. No additional dependencies.

To disable: `-DSOCKETS=OFF`

### Wayland
Wayland support. Subfeatures exist for each integration.

To disable: `-DWAYLAND=OFF`

Dependencies: `wayland` (libwayland-client), `wayland-scanner` (build-time),
`wayland-protocols >= 1.41`.

Subfeatures with no extra dependencies:
- `-DWAYLAND_WLR_LAYERSHELL=OFF` ([zwlr-layer-shell-v1])
- `-DWAYLAND_SESSION_LOCK=OFF` ([ext-session-lock-v1])
- `-DWAYLAND_TOPLEVEL_MANAGEMENT=OFF` ([zwlr-foreign-toplevel-management-v1], [ext-foreign-toplevel-list-v1])

[zwlr-layer-shell-v1]: https://wayland.app/protocols/wlr-layer-shell-unstable-v1
[ext-session-lock-v1]: https://wayland.app/protocols/ext-session-lock-v1
[zwlr-foreign-toplevel-management-v1]: https://wayland.app/protocols/wlr-foreign-toplevel-management-unstable-v1
[ext-foreign-toplevel-list-v1]: https://wayland.app/protocols/ext-foreign-toplevel-list-v1

#### Screencopy
Streams video from monitors and toplevels.

To disable: `-DSCREENCOPY=OFF`

Dependencies: `libgbm`, `egl`, `vulkan-headers` (build-time).

Per-protocol switches: `-DSCREENCOPY_ICC=OFF` ([ext-image-copy-capture-v1]),
`-DSCREENCOPY_WLR=OFF` ([zwlr-screencopy-v1]),
`-DSCREENCOPY_HYPRLAND_TOPLEVEL=OFF` ([hyprland-toplevel-export-v1]).

Capturing toplevels over ext-image-copy-capture-v1 also needs `WAYLAND_TOPLEVEL_MANAGEMENT`.

[ext-image-copy-capture-v1]: https://wayland.app/protocols/ext-image-copy-capture-v1
[zwlr-screencopy-v1]: https://wayland.app/protocols/wlr-screencopy-unstable-v1
[hyprland-toplevel-export-v1]: https://wayland.app/protocols/hyprland-toplevel-export-v1


#### Render Control
Use quickshell's render control for Wayland windows and report changed frame regions
to the compositor. Enable it in a shell with `//@ pragma RenderControl`.
It renders with OpenGL or Vulkan, following Qt Quick's graphics API (`QSG_RHI_BACKEND`).

Set `QS_FRAME_TRACE=1` to collect per-frame timings and presentation diagnostics.

To disable: `-DWAYLAND_RENDER_CONTROL=OFF`

Dependencies:
- `libgbm`
- `vulkan-headers` (build-time)

#### Sandboxed workers
The `Quickshell.Sandbox` module: QML in a confined process, shown inside the shell.
Linux only, and off by default elsewhere.

To disable: `-DSANDBOX=OFF`

Dependencies: `wayland` (libwayland-server), `libxkbcommon`. With the screencopy or render
control features, which bring the buffer code, also `libdrm` and the Vulkan headers: workers
then render on the GPU. With the network feature, `Qt6Network`: workers can then be given
single hosts to reach.

Runtime: `bubblewrap` 0.9 or later (`bwrap` in `PATH`) and unprivileged user namespaces.
Without them the module loads and `Sandbox.available` is false. Recommend it from the package
instead of requiring it. A user systemd instance adds memory and task limits per sandbox.

### X11
Panel windows for X11.

To disable: `-DX11=OFF`

Dependencies: `libxcb`

### Pipewire
Viewing and management of pipewire nodes.

To disable: `-DSERVICE_PIPEWIRE=OFF`

Dependencies: `libpipewire`

### StatusNotifier / System Tray, MPRIS, UPower, Notifications, Bluetooth, Network
DBus based services.

To disable: `-DSERVICE_STATUS_NOTIFIER=OFF`, `-DSERVICE_MPRIS=OFF`,
`-DSERVICE_UPOWER=OFF`, `-DSERVICE_NOTIFICATIONS=OFF`, `-DBLUETOOTH=OFF`,
`-DNETWORK=OFF`

Dependencies: `qt6dbus` (usually part of qt6base)

### PAM
User authentication.

To disable: `-DSERVICE_PAM=OFF`

Dependencies: `pam`

### Polkit
Polkit agents that prompt for authentication.

To disable: `-DSERVICE_POLKIT=OFF`

Dependencies: `polkit`, `glib`

### Hyprland
Hyprland integrations. Requires wayland, no extra dependencies.

To disable: `-DHYPRLAND=OFF`, or per feature `-DHYPRLAND_IPC=OFF`,
`-DHYPRLAND_GLOBAL_SHORTCUTS=OFF`, `-DHYPRLAND_FOCUS_GRAB=OFF`,
`-DHYPRLAND_SURFACE_EXTENSIONS=OFF`

### i3/Sway
i3 and Sway IPC. No dependency on wayland or x11.

To disable: `-DI3=OFF` or `-DI3_IPC=OFF`

## Windows and macOS
Wayland, X11, the DBus services, PipeWire, PAM, Polkit, Greetd, Bluetooth,
Network and the crash handler default to `OFF` on these platforms and are not
ported. Leave them off.

Dependencies:

- `cmake`, `ninja`
- Qt 6.8 or later with `qtbase`, `qtdeclarative`, `qtshadertools` and their
  private headers. The official Qt packages include them.
- `cli11`
- Windows: a MinGW toolchain, clang or gcc. The official `win64_llvm_mingw` Qt
  packages need the llvm-mingw release Qt built them with.

No `libdrm`, `pkg-config` or `spirv-tools` is needed. The build is the same
cmake invocation as below with `-DCMAKE_PREFIX_PATH` pointing at Qt.

`cmake --install` writes the library to `bin/dux-qt-runtime.dll` and its import
library to `lib/libdux-qt-runtime.a` on Windows. At runtime the dll needs the Qt
libraries, plugins and QML modules, plus the toolchain's C++ runtime, which is
`libc++.dll` and `libunwind.dll` with llvm-mingw.

To cross compile for Windows from Linux, use a toolchain file for llvm-mingw
and set `QT_HOST_PATH` to a native Qt of the same version, which provides moc,
qsb and the QML tools.

## Building
*For developers and prospective contributors: see [CONTRIBUTING.md](CONTRIBUTING.md).*

Only `ninja` builds are tested.

```sh
cmake -GNinja -B build \
  -DCMAKE_BUILD_TYPE=RelWithDebInfo \
  -DCMAKE_INSTALL_PREFIX=/usr \
  -DCMAKE_INSTALL_LIBDIR=lib \
  -DDISTRIBUTOR="your distribution" \
  -DGIT_REVISION="$(git rev-parse HEAD)" \
  [disable flags from above]
cmake --build build
DESTDIR=/path/to/stage cmake --install build
```

Features you do not supply dependencies for MUST be disabled with their flags
or the build fails. clang builds noticeably faster than gcc.
