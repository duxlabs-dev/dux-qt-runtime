# Sandboxed workers

`Quickshell.Sandbox` runs QML in a confined process and shows what it draws
inside the shell. It's for code the shell doesn't trust, such as plugins.
[examples/sandbox](../examples/sandbox) is a bar with one such widget.

It needs Linux, `bwrap` (bubblewrap 0.9 or later) in `PATH` and unprivileged
user namespaces. Without them `Sandbox.available` is false and
`unavailableReason` says what is missing. GPU drawing needs Linux 6.0. With
NVIDIA's driver, workers draw on the processor if Mesa's lavapipe is installed.
Where the user's systemd runs, each worker also gets limits for memory and
tasks. `limitsEnforced` tells.

```qml
import Quickshell.Sandbox

Sandbox {
  id: sandbox
  entry: Quickshell.shellPath("worker/shell.qml")
  readPaths: [pluginDir]
  running: true
  onRequest: request => {
    if (request.name !== "notify") return request.fail("not allowed");
    notify(String(request.args.text).slice(0, 200));
    request.reply();
  }
}
SandboxSurface { sandbox: sandbox; name: "pill" }
```

The entry is a normal config. It shows windows with `SandboxWindow` and talks
to the shell with the `SandboxHost` singleton. All that arrives in `onRequest`
comes from untrusted code. A request the handler doesn't answer fails.

## What a worker has

* The system's programs and libraries, fonts and icons, all read only. An empty
  home and `/tmp`, and the directory of its entry.
* A Wayland server inside the shell with only what windows need. No session
  bus, no compositor, no PipeWire, no screen capture and of the
  environment only language, paths, theme and the user's name. It can copy after the user clicked or typed
  in it, and gets the clipboard's text when the user presses a paste key.
* The shell's GPU. `gpu: false` takes it away.

## What the shell can grant

| Property | Gives |
| --- | --- |
| `readPaths`, `writePaths`, `devicePaths` | files and directories at their own paths |
| `mounts` | the same at other paths |
| `home` | a directory that is its home and stays |
| `networkHosts` | HTTPS to these names, at public addresses only |
| `network` | the whole network, the local one too |
| `hostProcesses` | asks the shell to run its programs, as requests named `process`. Answer with `request.spawn()` |
| `hostPrograms` | the same for these programs only. All others run inside the sandbox |
| `layerSurfaces` | panels and windows of its own on the screen. `layerMark` is drawn above them, and `windowsHidden` hides them |
| `ipcTargets` | its `IpcHandler` targets answer the shell's IPC, except `reservedIpcTargets` |

A path inside one that the worker can write is refused if a part of it is a
link, as the worker could have made it.

## What holds it there

1. bubblewrap: namespaces of its own for users, mounts, processes, IPC and
   network.
2. seccomp on every thread: no ptrace, mounts, namespaces, bpf, io_uring or
   keyrings, and no sockets beyond what the grants need.
3. Landlock, where the kernel has it: the same file rules again, nothing
   writable can be executed, and from ABI 6 no signals to processes outside.

Everything a worker sends is read on a thread of its own and has limits, so a
worker can't hold up the shell. One that goes over them is ended.

## What it doesn't stop

A worker can read all of a granted path and use up its share of the processor,
memory and GPU. Several together can take all the files the user may wait for
with epoll, and so can one where `limitsEnforced` is false. Many open pipes of a
worker make new ones of the user's other programs smaller. A GPU driver is a large surface for a worker to call into. A tap
arrives as a click. Other touch input, drag and drop, tablets and input methods
don't reach workers, and neither do X11 windows or sound.
