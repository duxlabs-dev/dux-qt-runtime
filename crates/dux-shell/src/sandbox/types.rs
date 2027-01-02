// Ported from dux-qt-runtime (LGPL-3.0-only).
//! The QML types, which are there on every system. What they do is in `system`.
use super::*;
use system::{Host, Item, Request, Sandbox};

class! {
    /// A call made by a sandboxed worker.
    ///
    /// Passed to `Sandbox.request`. Answer it with `reply()` or `fail()`. A request that is neither answered nor held
    /// by the time the signal's handlers return is failed.
    pub(super) REQUEST "SandboxRequest", mod request {
        qt: "qs::sandbox::SandboxRequest";
        kind: Kind::Abstract("SandboxRequests are created by a Sandbox.");
        state: |_| Rc::new(Request::default());
        props {
            // The name the worker called.
            NAME "name": Ty::String, flag::READONLY | flag::CONSTANT;
            // The arguments the worker passed. Written by untrusted code: check everything in it.
            ARGS "args": Ty::Var, flag::READONLY | flag::CONSTANT;
            // If the request still waits for an answer.
            PENDING "pending": Ty::Bool, flag::READONLY => Def::Bool(true);
        }
        methods {
            // Answer the request with a result.
            "reply" => |o, a| {
                system::reply(o, arg(a, 0));
                Ok(Value::Undefined)
            };
            // Refuse the request. The worker gets the message as the error.
            "fail" => |o, a| {
                system::fail(o, &arg(a, 0).text());
                Ok(Value::Undefined)
            };
            // Keep the request open after the signal handler returns, to answer it later. It is destroyed when the
            // worker stops.
            "hold" => |o, _| {
                system::hold(o);
                Ok(Value::Undefined)
            };
            // Answer a `process` request by running a program outside the sandbox, as the shell.
            //
            // A worker's `Process` and `Quickshell.execDetached()` don't start anything themselves. Each arrives as a
            // request named `process`, with `command`, `environment`, `clearEnvironment`, `workingDirectory` and
            // `detached` in `args` as the worker set them. Nothing runs unless the handler calls this, and what runs
            // is what the handler passes, not what the worker asked for:
            // - `command`: The program and its arguments. Required.
            // - `environment`: Changes to the shell's environment, as for `Process.environment`.
            // - `clearEnvironment`: Start from an empty environment.
            // - `workingDirectory`: Where the program runs. `/` when not given.
            // - `timeout`: Milliseconds after which the program is killed. Never when not given.
            // - `input`: False for a program that is to have no input, whatever the worker writes to it. What a
            //   program does can be all in its input. True when not given.
            // - `files`: The arguments of `command` that name a file of the worker's, as a list of
            //   `{ arg, from, mode }`. See below.
            // - `detached`: Run the program with no ties to the worker, as execDetached does.
            // - `tracked`: With `detached`, keep the shell's hold on the program. The worker is answered at once and
            //   hears no more of it, but it counts among the 64 programs a worker may have running, is killed at
            //   `timeout` and ends when the worker stops.
            //
            // The program's output goes to the worker's Process, and the worker can write to it and signal it. When
            // the worker stops it gets a SIGTERM, and is killed if it still runs five seconds later, unless detached.
            // A detached program, tracked or not, has no input and its output is dropped.
            //
            // A path means something else to the worker than on the host, where the program would open another file of
            // that name. With an entry in `files`, the shell opens what the path leads to for the worker, and the
            // program gets a path to that with the same file name. `arg` is the index in `command`, and `from` where in
            // that argument the path begins, as in `--file=/tmp/x.png`. The path has to be absolute. `mode` is one of:
            // - `"read"`: A regular file that is there.
            // - `"write"`: A regular file, made if it is not there. The program empties it if it does.
            // - `"path"`: The file by its place in the worker's directory, there or not, for a program that makes,
            //   replaces or removes it. The worker can put a link in that place at any time, which the program follows
            //   on the host: only for a worker trusted with that.
            //
            // The request fails and nothing runs if one of them can't be had. A program that asks where the path leads
            // and opens that, as with `realpath`, is told the worker's path, and opens the host's file there after all.
            // Use this only for programs that open what they get.
            //
            // The program runs with everything the shell can reach. A worker that can choose the program, an argument a
            // program runs, or a variable such as `LD_PRELOAD` is not confined any more.
            "spawn" => |o, a| {
                system::spawn(o, &arg(a, 0));
                Ok(Value::Undefined)
            };
        }
    }
}

class! {
    /// A confined process that runs QML and draws into the shell.
    ///
    /// Runs a QML file in a separate process with no access to the user's files, the session's services or the network,
    /// except for what is granted here. The worker's windows do not reach the real compositor: each one is shown by a
    /// `SandboxSurface` with the window's title as its name, and gets only the input that item receives.
    ///
    /// The worker talks to the shell through `SandboxHost`. Every call it makes arrives as a `request` for the shell to
    /// check and answer, so the shell decides what a worker can do.
    ///
    /// ```qml
    /// Sandbox {
    ///     id: sandbox
    ///     entry: Quickshell.shellPath("worker/shell.qml")
    ///     readPaths: [pluginDir]
    ///     context: ({ pluginDir: pluginDir, accent: "#ff8800" })
    ///     running: true
    ///
    ///     onRequest: request => {
    ///         if (request.name == "notify") {
    ///             notify(String(request.args.text).slice(0, 200));
    ///             request.reply();
    ///         } else request.fail("not allowed");
    ///     }
    /// }
    ///
    /// SandboxSurface {
    ///     sandbox: sandbox
    ///     name: "pill"
    /// }
    /// ```
    ///
    /// What confines the worker, all of which must hold for it to start:
    /// - Bubblewrap gives it its own user, mount, pid, ipc and network namespaces. It sees the system's programs and
    ///   libraries read only, an empty home with the user's fonts and icons, the entry's directory, and the granted
    ///   paths.
    /// - A syscall filter denies tracing, mounting, namespaces, io_uring, bpf and similar, and creating sockets other
    ///   than internet sockets under the `network` grant.
    /// - Landlock, where the kernel has it, repeats the file rules and makes what the worker can write not executable.
    ///
    /// If any of it is unavailable the worker does not start: see `available`.
    ///
    /// The worker has no access to the user's clipboard. What the user copies in its windows arrives as
    /// `clipboardCopied`, for the shell to put there. When the user presses Ctrl+V, Ctrl+Shift+V or Shift+Insert in one
    /// of them, the worker can read the text that is on the clipboard then, for two seconds.
    ///
    /// What the worker prints is logged by the shell under `quickshell.sandbox.worker`, with the sandbox's `objectName`
    /// in front if it has one.
    ///
    /// A granted path is the worker's to read in full, and a writable one to fill. Never grant a directory that holds
    /// the shell's own configuration, the record of what was granted, or anything the shell later executes.
    pub(super) SANDBOX "Sandbox", mod sandbox {
        qt: "qs::sandbox::Sandbox";
        state: |_| Rc::new(Sandbox::default());
        props {
            // Path of the QML file the worker runs, with the same rules as a shell's `shell.qml`. Its directory is
            // readable to the worker, unless the file comes from `mounts`. This is the shell's own trusted code: it
            // loads the untrusted part from one of the `readPaths`.
            ENTRY "entry": Ty::String;
            // Files and directories the worker can read and execute, at the same paths.
            READ "readPaths": Ty::Seq(&Ty::String);
            // Existing directories the worker can read and write, at the same paths. Files in them can't be executed,
            // and named pipes can't be made in them, where Landlock is available.
            //
            // A path given in `readPaths`, `mounts` or here can be inside one of these, or inside `home`. The worker
            // does not start if a part of it below the outer one is a link: a worker could have put it there to be
            // shown what it leads to. Otherwise a path can be a link, if that does not lead through a link inside one
            // of these either.
            WRITE "writePaths": Ty::Seq(&Ty::String);
            // Cameras the worker can use, by their device nodes: `["/dev/video0"]`. Only character devices named
            // `/dev/video` or `/dev/media` with a number are taken, and with anything else in the list the worker does
            // not start. One that is not plugged in when the worker starts is left out.
            DEVICES "devicePaths": Ty::Seq(&Ty::String);
            // Files and directories shown to the worker read only at a path other than their own, as a list of
            // `{ source, target }`. The target must not be inside another path the worker has. `entry` may name a file
            // under a target.
            //
            // A config's modules resolve from the directory of its entry, so this is how a worker gets a root made of
            // directories that are apart on the host:
            //
            //     mounts: [
            //         { source: Quickshell.shellPath("worker/shell.qml"), target: "/app/shell.qml" },
            //         { source: Quickshell.shellPath("Widgets"), target: "/app/Widgets" },
            //     ]
            //     entry: "/app/shell.qml"
            MOUNTS "mounts": Ty::Array;
            // If the worker shares the host's network. That is all of it, including services listening on localhost.
            // Without it the worker has an empty network namespace.
            NETWORK "network": Ty::Bool;
            // If the worker renders on the GPU the shell draws with.
            //
            // The worker then gets that GPU's render node, and the shell samples the buffers it renders instead of
            // copying them. This is what makes a worker as fast and as light as the shell's own UI, and it puts the GPU
            // driver within the worker's reach: a worker that can exploit the driver is no longer confined. Set it to
            // false for code that needs the stronger boundary more than the speed.
            //
            // Without a render node, or if the shell's renderer can't sample foreign buffers, the worker renders on the
            // CPU whatever this is: see `gpuActive`. It also does with NVIDIA's driver, which only draws for who may set
            // the modes of the screens, if Mesa's driver for the CPU is installed.
            GPU "gpu": Ty::Bool => Def::Bool(true);
            // If the running worker renders on the GPU.
            GPU_ACTIVE "gpuActive": Ty::Bool, flag::READONLY;
            // How many programs run that were asked for with `detached` and `tracked`, see `SandboxRequest.spawn()`.
            TRACKED "trackedPrograms": Ty::Int, flag::READONLY;
            // Render on the CPU, without a GPU's node in the sandbox, whatever `gpu` is.
            SOFTWARE "softwareRenderer": Ty::Bool;
            // A directory of the host that is the worker's home directory, for what it writes there to last. Empty for a
            // home that is gone when the worker stops. The worker sees it at the path of the real home directory, of
            // which it sees nothing but fonts and icons either way.
            HOME "home": Ty::String;
            // Hosts the worker may reach over HTTPS while it has no network of its own, such as
            // `["api.example.com", "*.cdn.example.com"]`. `*` alone is every public host. Has no effect with `network`.
            //
            // The worker's requests, `XMLHttpRequest` and `Image` sources included, go through the shell, which only
            // connects them to a listed name, on port 443, at a public address. The shell does not see what is sent: the
            // connection is TLS from end to end. Anything else a worker tries to reach fails as it does without this.
            HOSTS "networkHosts": Ty::Seq(&Ty::String);
            // If the worker's `Process` objects and `Quickshell.execDetached()` ask the shell to run the program instead
            // of starting it inside the sandbox. Without it they run confined with the worker: they see what the worker
            // sees.
            //
            // With this set, each one arrives as a `request` named `process` and runs only if the handler answers it
            // with `SandboxRequest.spawn()`.
            PROCESSES "hostProcesses": Ty::Bool;
            // With `hostProcesses`, the programs that are asked of the shell, by name: `["notify-send", "wl-copy"]`. A
            // command whose program is not one of them starts inside the sandbox, confined with the worker. A program
            // given with a path is known by its file name. Empty, the default, asks the shell for every command.
            //
            // An entry can be a program and its first argument, such as `"dms ipc"`. Only commands that start with both
            // are asked of the shell then, and any other use of the program runs the one inside the sandbox.
            //
            // Scripts and programs inside the sandbox reach them too, if they are installed on the host. Something else
            // is in the place of each there, first on the `PATH` and, for entries without an argument, at its path in
            // `/usr/bin`, `/bin` and `/usr/local/bin`. It arrives as the same `process` request, and passes on the
            // input, output, signals and exit code of the program the shell runs. The files such a command names are the
            // host's, not the sandbox's.
            PROGRAMS "hostPrograms": Ty::Seq(&Ty::String);
            // If the worker may put windows of its own on the screens, as a `PanelWindow` or a `WlrLayershell`: panels,
            // overlays, and what else is not shown inside a `SandboxSurface`.
            //
            // The shell shows each in a layer-shell window of its own, on the screen, in the layer, at the edges and
            // with the keyboard focus the worker asks for, and the worker sees the shell's screens by their names and
            // sizes. A worker has eight such windows at most. Such a window can cover the screen and take every key
            // typed while it is open, so this is for workers that are trusted with that.
            //
            // Only in a Wayland session. On X11 the worker gets none of these windows.
            LAYERS "layerSurfaces": Ty::Bool;
            // Something of the shell's own to draw on every window the worker has through `layerSurfaces`, and with that
            // set on every popup it opens, such as a badge that says whose window it is. Null for nothing.
            //
            // Each such window gets one instance, inside the shell's window and above everything the worker draws there:
            // the worker can neither cover nor remove it. It takes no pointer input from the worker's window unless it
            // is made to, and then only where the worker's window takes input. These properties of the instance are set,
            // if it has them:
            // - `keyboard`: If any of the worker's panels and overlays asks for the keyboard, for every key typed or
            //   once it is clicked, or it has a floating window. A `bool` that is the same on all of the worker's
            //   windows, as one can show a prompt for what is typed into another, and that follows what the worker asks
            //   for.
            // - `atBottom`: If the top of the window may be off the screen. A `bool`. Draw the mark at the bottom as
            //   well as at the top while it is true.
            // - `window`: The shell's window the instance is in.
            //
            // The top centre of a window is where a mark is seen. The worker can't move it off the screen: its windows
            // are no larger than the screen, margins below zero or past the opposite edge are cut off, its windows
            // together keep no more than a quarter of the screen's width or height free for themselves, and its popups
            // are kept on the screen. What is left is a window nearly as high as the screen that is not held to its top.
            // The panels of others can push that one up, which is when `atBottom` is true.
            //
            //     layerMark: Rectangle {
            //         required property bool keyboard
            //         visible: keyboard
            //         anchors.top: parent.top
            //         anchors.horizontalCenter: parent.horizontalCenter
            //         width: label.implicitWidth + 16
            //         height: label.implicitHeight + 8
            //         color: "#c00000"
            //
            //         Text {
            //             id: label
            //             anchors.centerIn: parent
            //             color: "white"
            //             text: "Plugin window"
            //         }
            //     }
            MARK "layerMark": Ty::Component;
            // Shows nothing of the windows the worker has through `layerSurfaces`, and gives them no input, until it is
            // false again. Its popups are closed and it can open none.
            //
            // A worker's window can lie over one of the shell's, in a higher layer or opened later, and let clicks
            // through to it. This is for while the shell asks the user something that is not to be covered. Windows the
            // worker has among the user's own stay: they are below.
            HIDDEN "windowsHidden": Ty::Bool;
            // If the worker's `IpcHandler` targets can be called through the shell's IPC, as
            // `dqr ipc call <target> <function>`.
            //
            // A target of the shell's own with the same name is the one that is called. A call into a worker does not
            // wait for it, so it returns nothing, and a worker's properties and signals are not reachable.
            TARGETS "ipcTargets": Ty::Bool;
            // Target names a worker with `ipcTargets` can't have.
            //
            // The shell's own targets win over a worker's only once they exist. This keeps the name of one that is made
            // later, or is disabled for now, from being taken by a worker in the meantime. A change applies to the
            // targets a worker lists from then on.
            RESERVED "reservedIpcTargets": Ty::Seq(&Ty::String);
            // Megabytes of memory the worker and everything it starts may use together, or 0 for no limit. Going over it
            // ends the worker.
            // With less than about 42 GB of memory the system can need a lower limit, about 380 with 16 GB, for the user's
            // other programs to still be able to wait for files. That one holds with 0 too.
            //
            // The limit holds for the sandbox as a whole where `limitsEnforced` is true. Elsewhere it only caps the
            // worker's own heap, and a worker that means to can use more.
            MEMORY "memoryLimit": Ty::Int => Def::Num(1024.);
            // Data handed to the worker, readable there as `SandboxHost.context`. Changes are sent while the worker runs.
            CONTEXT "context": Ty::Var, flag::COMPUTED;
            // If the worker should be running. Setting it starts or stops the worker; it turns false when the worker
            // exits or fails to start. Changes to the other properties apply the next time the worker starts.
            RUNNING "running": Ty::Bool, flag::COMPUTED;
            // The process id of the worker's bubblewrap, which everything in the sandbox runs under. 0 if the worker is
            // not running, and for a moment after `running` turns true, until the process has started.
            PID "processId": Ty::Int, flag::READONLY | flag::COMPUTED;
            // If the worker has confined itself and loaded its entry.
            READY "ready": Ty::Bool, flag::READONLY;
            // Why the worker last failed to start or stopped unexpectedly. Empty if it did not.
            ERROR "error": Ty::String, flag::READONLY;
            // If sandboxed workers can run on this system.
            AVAILABLE "available": Ty::Bool, flag::READONLY | flag::CONSTANT | flag::COMPUTED;
            // Why sandboxed workers cannot run on this system. Empty if they can.
            REASON "unavailableReason": Ty::String, flag::READONLY | flag::CONSTANT | flag::COMPUTED;
            // If workers run in a scope of the user's systemd, which limits the memory of a sandbox as a whole and the
            // number of processes in it. False where no user systemd is running.
            ENFORCED "limitsEnforced": Ty::Bool, flag::READONLY | flag::CONSTANT | flag::COMPUTED;
        }
        signals {
            // The worker called `SandboxHost.call()`. Check the request against what this worker is allowed, then answer
            // it.
            REQUESTED "request"("request");
            // The worker sent a message with `SandboxHost.send()`.
            MESSAGE "message"("name", "data");
            // The user copied text in one of the worker's windows. It is not on the user's clipboard until the shell
            // puts it there, by whatever means it has: on Wayland a client without the keyboard focus can't set
            // `Quickshell.clipboardText`.
            //
            // The text is what the worker says it is, 64 KiB at most. This comes no more than twice a second, and only
            // while the worker answers a click or a key it was given less than five seconds ago.
            COPIED "clipboardCopied"("text");
            // The worker ended without being stopped by `running`. `error` says why.
            EXITED "exited"("exitCode");
            // A worker was started or is gone.
            SESSION "sessionChanged";
        }
        methods {
            // Send a message to the worker, received as `SandboxHost.message`.
            "send" => |o, a| {
                system::send(o, &arg(a, 0).text(), arg(a, 1));
                Ok(Value::Undefined)
            };
        }
    }
}

class! {
    /// Shows a window of a sandboxed worker.
    ///
    /// Displays the window of a `Sandbox` worker whose title is `name`, and passes the pointer and keyboard input the
    /// item receives on to it. The worker sees nothing of where the item is, what is around it, or any input that goes
    /// elsewhere.
    ///
    /// The item's implicit size is the window's size, in the same logical pixels. By default the worker decides that
    /// size. With `fill` the worker's window follows the item's size instead. What the window has outside of the item is
    /// not drawn.
    ///
    /// Keys reach the worker while the item has active focus, which a press on it gives it unless `focusOnPress` is
    /// false. To keep a key for the shell, handle it with `Keys` on the item.
    ///
    /// The worker is told to draw only while the item is visible in a window that is being shown.
    pub(super) SURFACE "SandboxSurface": dux_quick::item::ITEM, mod surface {
        qt: "qs::sandbox::SandboxSurface";
        state: |_| Rc::new(Item::default());
        props {
            // The sandbox whose window to show.
            SANDBOX "sandbox": Ty::Object("Sandbox");
            // The title of the worker's window to show.
            NAME "name": Ty::String;
            // If the worker's window exists and has drawn.
            MAPPED "mapped": Ty::Bool, flag::READONLY;
            // Size of the worker's window. Empty until `mapped`.
            SIZE "surfaceSize": Ty::IntSize, flag::READONLY;
            // If the worker's window is told to take the size of the item. Without it the worker sizes its window.
            FILL "fill": Ty::Bool;
            // If a press on the item gives it keyboard focus.
            FOCUS "focusOnPress": Ty::Bool => Def::Bool(true);
        }
    }
}

class! {
    /// A window of a sandboxed worker, shown by the shell.
    ///
    /// Used in the QML a `Sandbox` worker runs. The shell shows the window in the `SandboxSurface` that has the same
    /// `name`, wherever it puts that item: a worker has no say in where its windows go, and can't open any other kind.
    ///
    /// The window is transparent by default and as large as `implicitWidth` and `implicitHeight`, which it follows as
    /// they change, unless the shell's `SandboxSurface.fill` sizes it instead.
    ///
    /// ```qml
    /// SandboxWindow {
    ///     name: "pill"
    ///     implicitWidth: label.implicitWidth + 16
    ///     implicitHeight: 28
    ///
    ///     Text {
    ///         id: label
    ///         anchors.centerIn: parent
    ///         text: SandboxHost.context.label ?? ""
    ///     }
    /// }
    /// ```
    pub(crate) WINDOW "SandboxWindow": crate::window::WINDOW, mod window {
        qt: "qs::sandbox::SandboxWindowInterface";
        state: |_| Rc::new(crate::window::Sandboxed::default());
        props {
            // The name the shell finds the window by.
            NAME "name": Ty::String;
        }
    }
}

class! {
    /// The shell, as seen from a sandboxed worker.
    ///
    /// Inside a `Sandbox` worker this is the only way to reach anything outside of it. The shell decides what each call
    /// may do; a call it does not allow fails.
    ///
    /// ```qml
    /// Text {
    ///     text: SandboxHost.context.greeting ?? ""
    ///
    ///     Component.onCompleted: SandboxHost.call("notify", { text: "hello" }, (result, error) => {
    ///         if (error) console.warn("refused:", error);
    ///     })
    /// }
    /// ```
    pub(super) HOST "SandboxHost", mod host {
        qt: "qs::sandbox::SandboxHost";
        kind: Kind::Singleton;
        state: |_| Rc::new(Host);
        props {
            // If this process is a sandboxed worker. Everything else here does nothing if not.
            CONNECTED "connected": Ty::Bool, flag::READONLY | flag::CONSTANT;
            // The data the shell set as `Sandbox.context`.
            CONTEXT "context": Ty::Var, flag::READONLY | flag::COMPUTED;
        }
        signals {
            // The shell sent a message with `Sandbox.send()`.
            MESSAGE "message"("name", "data");
        }
        methods {
            // Ask the shell to do something. `callback(result, error)` is called with the shell's answer; `error` is a
            // string if the shell refused or the call failed, undefined otherwise.
            "call" => |o, a| {
                system::call(o, &arg(a, 0).text(), arg(a, 1), &arg(a, 2));
                Ok(Value::Undefined)
            };
            // Send a message to the shell, received as `Sandbox.message`.
            "send" => |o, a| {
                system::tell(o, &arg(a, 0).text(), arg(a, 1));
                Ok(Value::Undefined)
            };
        }
    }
}
