# dux-qt-runtime

Shared QML runtime for Dux apps. Based on
[quickshell](https://quickshell.outfoxxed.me) by outfoxxed, with changes for
loading the runtime into an app's own process. Apps such as dms use
`libdux-qt-runtime.so.0` to run their UI under their own name without installing
`qs`.

The upstream QML imports, config format, pragmas, IPC commands, runtime paths
and plugin support are retained. Use the quickshell docs for those APIs.
The additions below are specific to this fork.

Linux and the BSDs get every module. Windows and macOS get the portable ones,
see [Windows and macOS](#windows-and-macos).

The upstream base is `9b0f339b`, after v0.3.2. See [UPSTREAM.md](UPSTREAM.md)
for the included patches and modification history.

## Build

Requires Qt 6.8 or later. See [BUILD.md](BUILD.md) for dependencies and
packaging details.

```sh
cmake -GNinja -B build -DCMAKE_BUILD_TYPE=RelWithDebInfo \
  -DCMAKE_INSTALL_PREFIX=/usr -DCMAKE_INSTALL_LIBDIR=lib -DDISTRIBUTOR=yourname
cmake --build build
cmake --install build
```

Installs the shared library, C header and `dux-qt-runtime.pc`. QML modules are
built into the library. There is no separate QML install, desktop entry, icon
or `qs` symlink. The internal CMake target is named `quickshell`.

jemalloc is disabled by default. The crash handler is on by default on Linux
and needs `cpptrace`; `-DCRASH_HANDLER=OFF` builds without it. Set
`-DBUILD_EXECUTABLE=ON` to also build a standalone executable named
`dux-qt-runtime`.

## Use

The C API is declared in `include/dux-qt-runtime/dux_qt_runtime.h`:

```c
#include <dux-qt-runtime/dux_qt_runtime.h>

int dqr_main(int argc, char** argv);
const char* dqr_version(void);
const char* dqr_git_revision(void);
```

Pass the quickshell command line to `dqr_main`, including `argv[0]`. It returns
the command's exit status. Run it on the main thread, once per process.
`dqr_version` and `dqr_git_revision` return the library's build version and
commit.

### Wrappers

A wrapper passes its command line to `dqr_main`. [example](example) has four,
with a `shell.qml` to run. The full set, with Go, Rust, LuaJIT and Bun, is at
[duxlabs.dev/docs/qtruntime/wrappers](https://duxlabs.dev/docs/qtruntime/wrappers).

In C, with the header and `dux-qt-runtime.pc` installed:

```c
#include <dux-qt-runtime/dux_qt_runtime.h>

int main(int argc, char** argv) { return dqr_main(argc, argv); }
```

```sh
cc example/main.c $(pkg-config --cflags --libs dux-qt-runtime) -o hello
./hello -p example/shell.qml
```

Without a compiler, with only the library installed:

```python
#!/usr/bin/env python3
import ctypes
import signal
import sys

signal.signal(signal.SIGINT, signal.SIG_DFL)

lib = ctypes.CDLL("libdux-qt-runtime.so.0")
lib.dqr_main.argtypes = [ctypes.c_int, ctypes.POINTER(ctypes.c_char_p)]
lib.dqr_main.restype = ctypes.c_int

args = [arg.encode() for arg in sys.argv]
argv = (ctypes.c_char_p * (len(args) + 1))(*args, None)
sys.exit(lib.dqr_main(len(args), argv))
```

```sh
example/run.py -p example/shell.qml
```

`example/run.rb` does the same with Ruby's `fiddle`. `example/run.sh` is a bash
script that hands the call to `python3`, as bash cannot call into a library.

Python and Ruby install their own signal handlers, and those did not run while
`dqr_main` was running: Ctrl+C had no effect on either, nor SIGTERM on Ruby.
The wrappers put the default handlers back first.

For Go, use `github.com/duxlabs-dev/dux-go/qtruntime`. The package starts another
instance of the app with the `qs` subcommand, then loads the library using
purego. It requires no cgo. Other commands do not load Qt.

Library lookup order:

1. An embedded library extracted by the app.
2. `libdux-qt-runtime.so.0` in the executable's directory.
3. `../lib/<binary name>/libdux-qt-runtime.so.0`, relative to that directory.
4. `libdux-qt-runtime.so.0` through the system loader.

If none loads, it falls back to the old `libdux-qt-base.so.0` and its `dqb_*`
functions.

## Renamed from dux-qt-base

This library was `dux-qt-base` with `dqb_*` functions. The `dux-qt-runtime`
packages provide and replace `dux-qt-base`, so apps built before the rename
need a rebuild against `libdux-qt-runtime`.

## Windows and macOS

The build leaves out Wayland, X11, DBus and the system services, so the QML
modules are `Quickshell`, `Quickshell.Io` and `Quickshell.Widgets`. A config
that imports a service module does not load there.

`Quickshell.Wayland` stays importable with the two types apps use, so the same
QML runs everywhere. Any build without Wayland gets this version of the module:

- `ToplevelManager` lists the windows of the app itself as `Toplevel`s, with
  the same properties and functions as on Wayland. `activate()` restores,
  raises and focuses the window.
- `BackgroundEffect.blurRegion` is accepted and has no effect. There is no
  blur outside of Wayland yet.

The library is `dux-qt-runtime.dll` with the import library `libdux-qt-runtime.a` on
Windows. On macOS CMake names it `libdux-qt-runtime.0.dylib`.

What differs from Linux:

- Runtime files go to `XDG_RUNTIME_DIR` if it is set, otherwise to the user's
  temp dir. Nothing clears that dir at logout, so old instance dirs stay.
- Named configs are looked up in `~/.config/quickshell`, then in Qt's
  generic config locations.
- `Socket` and `SocketServer` are named pipes on Windows. The instance IPC
  socket is one too.
- Windows has no signals. `Process.running = false` kills the process, and
  `Process.signal()` only acts on SIGTERM and SIGKILL, by killing it.
- `--daemonize` is not available.
- `RenderControl` and `DiskCache` are accepted and do nothing. Render control
  is Wayland only and the disk cache needs a runtime dir in memory.
- On Windows the `tooling` command links files into the config dir, which needs
  an account that may create symbolic links.
- Icon lookup still follows the XDG layout: `XDG_DATA_DIRS`, `~/.icons` and
  Qt's generic data location.

Windows is built with llvm-mingw and tested under Wine. MSVC is untested. The
macOS build is compile checked only so far.

## QML additions

- Icon lookup: `Quickshell.iconTheme`, `Quickshell.iconIndexRevision` and
  `Quickshell.iconFile()`. A background task indexes the theme.
  `iconFile()` reads that index without filesystem access.
- Icon theme changes: `Quickshell.iconTheme` follows the system's icon theme
  while none is set, and `Quickshell.iconThemeRevision` increases when it changes.
  `image://icon/` URLs take `rev` as their last parameter, as in
  `Quickshell.iconPath("folder") + "?rev=" + Quickshell.iconThemeRevision`,
  so an image reloads when the theme changes. A platform theme that swaps
  the icon theme without a theme or palette event (qt6ct, icons alone) is
  noticed at the next such event, or when a window is shown.
- Icon colors: `color=rrggbb` before `rev` in an `image://icon/` URL, as in
  `?color=e6e9ef&rev=1`, replaces the `ColorScheme-Text` color in the
  `current-color-scheme` stylesheet of the icon theme's plain SVGs. Check for it
  with `Quickshell.hasVersion(0, 4, ["icon-color"])`.
- String storage: `Quickshell.createStringMap()` stores entries outside the
  JavaScript heap.
- Animation timing: `Quickshell.frameDelta()`, `Quickshell.springCoefficients()`
  and `Quickshell.springFrameCoefficients()`.
- Window properties: `FloatingWindow.appId`, `FloatingWindow.foreignParent`
  and `inputOnly`.
- Layer focus: `WlrLayershell.focusOnMap` and
  `WlrLayershell.releaseKeyboardFocus()`.
- Confined processes: `Sandbox`, `SandboxSurface`, `SandboxWindow` and
  `SandboxHost` in `Quickshell.Sandbox`, see [Sandboxed workers](#sandboxed-workers).

`inputOnly` and the layer focus additions require `RenderControl`.
Without it, `frameDelta()` returns the supplied frame time unchanged.

The notification server sends `ActivationToken` before `ActionInvoked`.

Add `//@ pragma DiskCache` to load a config through the VFS mirror and enable
the QML disk cache. The runtime also frees unused render buffers, respects
requested image sizes and delays creating the preprocessing engine until it
is needed. On glibc, startup sets the malloc mmap and trim thresholds unless
they have been configured through the environment.

Ten seconds after a config loads, the runtime collects JavaScript garbage,
drops unused compiled components and returns freed heap pages to the system.
It also unmaps the resident pages of the host executable and of LLVM, which
startup touched and which come back from the page cache if they are needed.

## Sandboxed workers

`Quickshell.Sandbox` runs QML in a confined process and shows what it draws
inside the shell. It is meant for code the shell does not trust, such as third
party plugins. Linux only; it needs `bwrap` (Bubblewrap) at runtime.

```qml
import Quickshell.Sandbox

Sandbox {
  id: sandbox
  entry: Quickshell.shellPath("worker/shell.qml")
  readPaths: [pluginDir]
  running: true

  onRequest: request => {
    if (request.name == "notify") {
      notify(String(request.args.text).slice(0, 200));
      request.reply();
    } else request.fail("not allowed");
  }
}

SandboxSurface {
  sandbox: sandbox
  name: "pill"
}
```

The worker is the same program started again, so nothing extra is installed.
Its entry is a normal config that uses `SandboxWindow` for what it shows and
the `SandboxHost` singleton to talk to the shell. [example/sandbox](example/sandbox)
is a bar with one sandboxed widget. `mounts` shows files and directories at
other paths than their own, which is how a worker gets a config root made of
directories that are apart on the host.

What a worker has:

- The system's programs and libraries, read only, and the user's fonts and
  icon themes. An empty home, an empty `/tmp`, its entry's directory and the
  paths granted with `readPaths` and `writePaths`. No other file of the user
  exists for it.
- Its own process, IPC and network namespaces. No session bus, no compositor
  socket, no PipeWire and an empty environment. `network: true` shares the
  host's network instead.
- The GPU the shell renders with: that device's render node and its directory
  in sysfs, with NVIDIA's driver also its own device nodes, and no other GPU.
  `gpu: false` takes it away.
- One connection to a Wayland server inside the shell that only speaks
  `wl_compositor`, `wl_shm`, `xdg_wm_base`, `wl_seat`, `wl_output`, viewporter,
  fractional scale and, with the GPU, `zwp_linux_dmabuf_v1`. It has no
  clipboard, no screen capture, no layer shell and no other client.
- Popups. A `PopupWindow` of a worker's window, a menu for one, is shown by a
  popup of the shell's own at the place the worker asked for, next to the
  `SandboxSurface` that shows the window. It closes when either side closes
  it. A popup of a popup is not shown, and a window has eight at most.
- With `layerSurfaces: true`, windows of its own on the screens. A
  `PanelWindow` of the worker's is shown by a layer-shell window of the
  shell's with the worker's surface in it: on the screen, in the layer, at
  the anchors and margins, with the exclusive zone, the keyboard focus and
  the input mask the worker set, and at the size the shell's compositor gives
  that window. The worker then sees the shell's screens by name and size in
  `Quickshell.screens`, instead of one made-up screen. Popups work on such a
  window as on any other. A worker has eight of them at most, their namespace
  is `plugin` unless it is made of letters, digits, `_`, `:` and `-`, and
  they go when the worker does. Such a window can cover a screen and take
  every key typed while it is open, so this is off unless the shell turns it
  on. On X11 the worker gets none. A `FloatingWindow` of the worker's is shown by a floating window of
  the shell's the same way, with the worker's title and size bounds, and
  counts among the eight. Closing it asks the worker to close its own.
  `layerMark` is a component of the shell's that each of these windows, and
  each popup of the worker's, gets an instance of, above everything the
  worker draws in it: a badge that says whose window it is. The instance's
  `keyboard` is true on all of them while any of its layer-shell windows asks
  for the keyboard or it has a floating window, and its `window` is the shell's window. The top centre of
  a window stays on the screen: a window is no larger than the screen,
  margins are cut to what keeps it there, the worker's exclusive zones take a
  quarter of the screen at most, and popups slide. Panels of others can still
  push up a window that is nearly as high as the screen and not held to its
  top. `atBottom` is true for that one, to be marked at the bottom too.
  While `windowsHidden` is true these windows show nothing and get no input,
  and popups close: for a question of the shell's that nothing of a worker's
  may cover.
- Pointer input while the pointer is over its `SandboxSurface`, and keys while
  that item has focus. Its windows get a size, a scale and the keyboard
  layout, and nothing about where they are shown.
- One message channel. Each `SandboxHost.call()` arrives as `Sandbox.request`
  for the shell to check and answer. A request the shell does not answer fails.

A worker renders on the GPU and the shell samples its buffers where they are,
without a copy. The shell takes 32 bit RGB in a format and modifier its own
renderer imports, with the planes a driver's modifier adds for its own use,
checks the size of the pixels against their file, and gives a buffer back to
the worker once its scene has moved on to the next one. A buffer the driver will not import ends the worker. `Sandbox.gpuActive`
says if a worker got the GPU. It does not when the shell has no render node
or cannot import buffers, as with the software backend; the worker then
renders with OpenGL on the CPU and the shell copies each frame. A worker with
`softwareRenderer: true` always draws on the CPU, without shader effects.

Two things a worker cannot do itself can go through the shell:

- `hostProcesses: true` sends its `Process` objects and `execDetached()` calls
  to the shell as requests named `process`. Nothing runs unless the handler
  answers with `request.spawn()`, and what runs is the command line, the
  environment and the directory the handler passes. Output, input and signals
  are carried both ways, and the program ends with the worker: a SIGTERM, and
  five seconds to finish what it is at. Without it a
  worker's processes run confined with it. `detached: true` in `spawn()` lets
  the program outlive the worker, uncounted, and `tracked: true` with it
  answers the worker the same way but counts, times and ends the program like
  any other.
  `files: [{ arg: 1, mode: "read" }]` in `spawn()` says which arguments name a
  file: the shell opens it as the worker sees it, and the program gets a path
  to that instead of the host's file of the same name.
  `hostPrograms: ["notify-send", "wl-copy"]` narrows that to the programs it
  names. Any other command starts inside the sandbox, as without
  `hostProcesses`: it sees the worker's files and nothing of the session. The
  shell refuses a request for one that is not named, however it was made.
  An entry can name a first argument as well: with `"dms ipc"`, `dms ipc call`
  is the shell's to run and `dms version` runs inside the sandbox. A script of
  the worker's reaches the named programs too, by name or by their path in
  `/usr/bin`: each one the host has is replaced in the sandbox by a stand-in
  that makes the same request and passes on input, output, signals and exit
  code.
- `networkHosts: ["api.example.com", "*.cdn.example.com"]` lets its HTTP stack
  reach those names over TLS on port 443, at public addresses only and not on
  the machine's own networks, whose IPv6 addresses are public too. Requests,
  `XMLHttpRequest` and image sources included, go to a proxy on the worker's
  own loopback and from there to the shell, which looks the name up and
  connects it or refuses. The worker has no other socket and no name service.
  What it starts inside the sandbox finds the proxy in `HTTPS_PROXY`, so
  `curl https://api.example.com/` there reaches the same hosts.

With `ipcTargets: true` a worker's `IpcHandler` targets are called through
the shell's IPC. A target of the shell's own with the same name comes first,
once it exists. `reservedIpcTargets: ["lock"]` keeps a name from every worker
of that `Sandbox` whether or not the shell has a handler for it yet.

A worker's home directory is empty and is gone when it stops. `home` names a
directory of the host to be it instead, for what the worker writes there to
last: it sees that directory at the path of the user's home, of which it still
sees only fonts and icons.

A granted path inside a writable one, or inside `home`, is refused if any part
of it below the outer one is a link, as the worker could have put it there. A
granted path can itself be a link to elsewhere, as long as no link on the way is
inside something the worker can write.

What holds it there, all of which must apply or the worker does not start:

1. Bubblewrap: user, mount, pid, ipc, uts and network namespaces, with every
   mount read only except the granted writable ones and size limited tmpfs.
2. A seccomp filter on every thread: no ptrace, mounts, namespaces, bpf,
   io_uring, keyrings or kernel modules, and no new sockets (internet sockets
   only, with `network: true`; TCP on its own loopback only, with
   `networkHosts`).
3. Landlock, where the kernel has it: the same file rules again, nothing
   writable is executable, no named pipes in directories of the host (a
   program of the user's would hang on opening one), no TCP without the
   network grant (one loopback port with `networkHosts`), and from ABI 6 no
   signals or abstract sockets outside the sandbox. A host with threads of its
   own before `dqr_main` (a Go program) is started once more inside the
   Landlock domain so every thread is in it.

Where the user's systemd is running, each sandbox is a scope with `MemoryMax`
set to `memoryLimit` and 256 tasks. `Sandbox.limitsEnforced` says if that is
the case; without it only the worker's own heap is capped. With less than about
42 GB of memory the limit can be lower, as the memory is also what keeps a worker
from taking all the files that the user's programs together may wait for with
epoll.

The shell disconnects a worker that sends a buffer over 8192 pixels on an axis
or 16 megapixels, holds over 256 MiB of surface content, 64 surfaces or 4096
protocol objects, commits more than 1000 frames a second, or sends more than
16 MiB or 4000 messages a second on the message channel. The first frame of a
surface, and one that replaces a frame never shown, count once more for every
256 KiB or 256 rows copied. It also disconnects one that sends files or too many
values (128 Ki in a message, 256 Ki a second) on the message channel. Calls are
refused while 256 of them, or 8 MiB, wait for an answer. A worker has 192 open
buffer files, 64 processes and 32 connections through the shell at most, and
gets no more of any while the shell has three quarters of the files open that it
may. It gets 600 new connections a minute. What it prints is no longer logged
after the first MiB, of which it gets back 512 bytes a second.

A worker draws frames only while its `SandboxSurface` is visible in a shown
window. An idle one uses no CPU. Measured on machines without a GPU, where a
worker renders with OpenGL on the CPU (Fedora 45, aarch64, Mesa 26.2): the
example's worker held 68 MiB of private memory, and 21 MiB with
`softwareRenderer: true`. First frame 140 ms and 72 ms after `running` is
set. A worker that is `dms` running a plugin with the shared widgets held
41 MiB before it showed anything and 88 MiB with a surface shown.

On a GPU (x86-64, Qt 6.12, a Radeon 890M on Mesa 26.3 and an RTX 4070 on
NVIDIA's driver): two workers that are `dms` running 27 plugins between
them held 56 MiB of anonymous memory each on the Radeon, with 78 and 15 MiB
of GPU memory, and 61 MiB each on the NVIDIA. That is with
`//@ pragma RenderControl` in the worker's entry, which draws all of a
worker's windows with one renderer. Qt's own render loop makes one for each
window, and the same workers then held 77 and 84 MiB on the Radeon. Give a
worker's entry the pragma.

Not covered: a granted path is the worker's to read in full, and a worker can
use its CPU, memory and GPU allowance. Several together can take all the files
the user may wait for with epoll, and so can one without the systemd scope. Many
open pipes of a worker make new ones of the user's other programs smaller. A GPU driver is a large surface that a
worker with the render node can call into. Drag and drop, touch, tablet and
input methods are not passed to workers.

## Rendering

Add `//@ pragma RenderControl` for offscreen rendering with partial damage
on OpenGL or Vulkan. This requires `WAYLAND_RENDER_CONTROL`, which is enabled
in the default build.

Each window gets a render thread and graphics device. To render on the GUI
thread, set `QS_RENDER_THREAD=0`. Hiding a window releases its surface buffers.
Its thread and device stay for the next window to show, one pair at most.
Windows with `inputOnly` use a transparent pixel scaled to the window size.

A window that has not drawn for three seconds keeps one buffer and frees its
render targets and depth buffer. An `inputOnly` window frees its scene and
device after the same time. Two seconds later the device allocates and frees a
small texture, which is when Mesa drops the buffers it cached from those frees.

On OpenGL a frame redraws only its damaged part. Set `QS_NO_PARTIAL_REPAINT=1`
to redraw whole frames.

For frame timing logs, set:

```sh
export QS_FRAME_TRACE=1
export QT_LOGGING_RULES='quickshell.wayland.rendercontrol.frame.debug=true;quickshell.wayland.rendercontrol.presentation.debug=true'
```

The frame log records CPU time for polish, sync and rendering, plus buffer
allocations. The presentation log records compositor feedback, refresh
intervals and time since the frame request and the window's last input event.
Match entries by frame serial. GPU execution time is not measured.
Presentation logging requires compositor support for `wp_presentation`.

Build and contribution policies are in [HACKING.md](HACKING.md) and
[CONTRIBUTING.md](CONTRIBUTING.md).

## License

LGPL-3.0-only. The license texts are [LICENSE](LICENSE) and
[LICENSE-GPL](LICENSE-GPL); the modification notice is in
[UPSTREAM.md](UPSTREAM.md). When distributing an app linked to this library,
include both licenses and a notice of its use under the LGPL. See section 4
of [LICENSE](LICENSE) for the full terms.
