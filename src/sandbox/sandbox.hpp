#pragma once

#include <memory>
#include <optional>

#include <qbytearray.h>
#include <qelapsedtimer.h>
#include <qhash.h>
#include <qjsonarray.h>
#include <qjsonobject.h>
#include <qjsonvalue.h>
#include <qlist.h>
#include <qobject.h>
#include <qpointer.h>
#include <qprocess.h>
#include <qqmlcomponent.h>
#include <qqmlintegration.h>
#include <qsocketnotifier.h>
#include <qstring.h>
#include <qtclasshelpermacros.h>
#include <qtimer.h>
#include <qtmetamacros.h>
#include <qtypes.h>
#include <qvariant.h>

#include "../core/reload.hpp"
#include "workerfiles.hpp"

namespace qs::sandbox {

class Channel;
class ClientSession;
class HostProcess;
class NetProxy;
class Sandbox;

///! A call made by a sandboxed worker.
/// Passed to @@Sandbox.request(s). Answer it with @@reply() or @@fail().
/// A request that is neither answered nor held by the time the signal's handlers
/// return is failed.
class SandboxRequest: public QObject {
	Q_OBJECT;
	QML_ELEMENT;
	QML_UNCREATABLE("SandboxRequests are created by a Sandbox.");
	// clang-format off
	/// The name the worker called.
	Q_PROPERTY(QString name READ name CONSTANT);
	/// The arguments the worker passed. Written by untrusted code: check everything in it.
	Q_PROPERTY(QJsonValue args READ args CONSTANT);
	/// If the request still waits for an answer.
	Q_PROPERTY(bool pending READ isPending NOTIFY pendingChanged);
	// clang-format on

public:
	explicit SandboxRequest(
	    Sandbox* sandbox,
	    qint64 id,
	    QString name,
	    QJsonValue args,
	    qsizetype size
	);

	/// Answer the request with a result.
	Q_INVOKABLE void reply(const QJsonValue& result = QJsonValue());
	/// Refuse the request. The worker gets the message as the error.
	Q_INVOKABLE void fail(const QString& error);
	/// Keep the request open after the signal handler returns, to answer it later.
	/// The request is destroyed when the worker stops.
	Q_INVOKABLE void hold();
	/// Answer a `process` request by running a program outside the sandbox, as the shell.
	///
	/// A worker's @@Quickshell.Io.Process and @@Quickshell.Quickshell.execDetached() do not
	/// start anything themselves. Each arrives as a request named `process`, with `command`,
	/// `environment`, `clearEnvironment`, `workingDirectory` and `detached` in @@args as the
	/// worker set them. Nothing runs unless the handler calls this, and what runs is what the
	/// handler passes, not what the worker asked for:
	/// - `command`: The program and its arguments. Required.
	/// - `environment`: Changes to the shell's environment, as for @@Quickshell.Io.Process.environment.
	/// - `clearEnvironment`: Start from an empty environment.
	/// - `workingDirectory`: Where the program runs. `/` when not given.
	/// - `timeout`: Milliseconds after which the program is killed. Never when not given.
	/// - `input`: False for a program that is to have no input, whatever the worker writes to
	///   it. What a program does can be all in its input. True when not given.
	/// - `files`: The arguments of `command` that name a file of the worker's, as a list of
	///   `{ arg, from, mode }`. See below.
	/// - `detached`: Run the program with no ties to the worker, as execDetached does.
	/// - `tracked`: With `detached`, keep the shell's hold on the program. The worker is
	///   answered at once and hears no more of it, but it counts among the 64 programs a
	///   worker may have running, is killed at `timeout` and ends when the worker stops.
	///
	/// The program's output goes to the worker's Process and the worker can write to it and
	/// signal it. When the worker stops it gets a SIGTERM, and is killed if it still runs five
	/// seconds later, unless detached. A detached program, tracked or not, has no input and its
	/// output is dropped.
	///
	/// A path means something else to the worker than on the host, where the program would
	/// open another file of that name. With an entry in `files`, the shell opens what the path
	/// leads to for the worker, and the program gets a path to that with the same file name.
	/// `arg` is the index in `command`, and `from` where in that argument the path begins, as
	/// in `--file=/tmp/x.png`. The path has to be absolute. `mode` is one of:
	/// - `"read"`: A regular file that is there.
	/// - `"write"`: A regular file, made if it is not there. The program empties it if it does.
	/// - `"path"`: The file by its place in the worker's directory, there or not, for a program
	///   that makes, replaces or removes it. The worker can put a link in that place at any
	///   time, which the program follows on the host: only for a worker trusted with that.
	///
	/// The request fails and nothing runs if one of them cannot be had. A program that asks
	/// where the path leads and opens that, as with `realpath`, is told the worker's path, and
	/// opens the host's file there after all. Use this only for programs that open what they get.
	///
	/// > [!WARNING] The program runs with everything the shell can reach. A worker that can
	/// > choose the program, an argument a program runs, or a variable such as `LD_PRELOAD`
	/// > is not confined any more.
	Q_INVOKABLE void spawn(const QVariantMap& options);

	[[nodiscard]] QString name() const { return this->mName; }
	[[nodiscard]] QJsonValue args() const { return this->mArgs; }
	[[nodiscard]] bool isPending() const { return this->mPending; }
	[[nodiscard]] bool isHeld() const { return this->mHeld; }
	// Bytes the worker sent for it.
	[[nodiscard]] qsizetype size() const { return this->mSize + this->input.size(); }

	// What the worker writes to a program that the shell has yet to start.
	void addInput(const QByteArray& data) { this->input.append(data); }
	void endInput() { this->inputEnded = true; }
	// The worker that asked is gone, and the answer would go to the next.
	void abandon() { this->mPending = false; }
	void passInput(HostProcess* process, qint64 room);

signals:
	void pendingChanged();

private:
	void finish(bool ok, const QJsonValue& result, const QString& error);

	QPointer<Sandbox> sandbox;
	qint64 id;
	QString mName;
	QJsonValue mArgs;
	bool mPending = true;
	bool mHeld = false;
	qsizetype mSize;
	QByteArray input;
	bool inputEnded = false;
};

///! A confined process that runs QML and draws into the shell.
/// Runs a QML file in a separate process with no access to the user's files, the session's
/// services or the network, except for what is granted here. The worker's windows do not reach
/// the real compositor: each one is shown by a @@SandboxSurface with the window's title as its
/// name, and gets only the input that item receives.
///
/// The worker talks to the shell through @@SandboxHost. Every call it makes arrives as a
/// @@request(s) for the shell to check and answer, so the shell decides what a worker can do.
///
/// ```qml
/// Sandbox {
///   id: sandbox
///   entry: Quickshell.shellPath("worker/shell.qml")
///   readPaths: [pluginDir]
///   context: ({ pluginDir: pluginDir, accent: "#ff8800" })
///   running: true
///
///   onRequest: request => {
///     if (request.name == "notify") {
///       notify(String(request.args.text).slice(0, 200));
///       request.reply();
///     } else request.fail("not allowed");
///   }
/// }
///
/// SandboxSurface {
///   sandbox: sandbox
///   name: "pill"
/// }
/// ```
///
/// What confines the worker, all of which must hold for it to start:
/// - Bubblewrap gives it its own user, mount, pid, ipc and network namespaces. It sees the
///   system's programs and libraries read only, an empty home with the user's fonts and icons,
///   the entry's directory, and the granted paths.
/// - A syscall filter denies tracing, mounting, namespaces, io_uring, bpf and similar, and
///   creating sockets other than internet sockets under the @@network grant.
/// - Landlock, where the kernel has it, repeats the file rules and makes what the worker can
///   write not executable.
///
/// If any of it is unavailable the worker does not start: see @@available.
///
/// The worker has no access to the user's clipboard. What the user copies in its windows
/// arrives as @@clipboardCopied(s), for the shell to put there. When the user presses Ctrl+V,
/// Ctrl+Shift+V or Shift+Insert in one of them, the worker can read the text that is on the
/// clipboard then, for two seconds.
///
/// What the worker prints is logged by the shell under `quickshell.sandbox.worker`, with
/// the sandbox's `objectName` in front if it has one.
///
/// > [!WARNING] A granted path is the worker's to read in full, and a writable one to fill.
/// > Never grant a directory that holds the shell's own configuration, the record of what was
/// > granted, or anything the shell later executes.
class Sandbox: public PostReloadHook {
	Q_OBJECT;
	QML_ELEMENT;
	// clang-format off
	/// Path of the QML file the worker runs, with the same rules as a shell's `shell.qml`.
	/// Its directory is readable to the worker, unless the file comes from @@mounts.
	/// This is the shell's own trusted code: it loads the untrusted part from one of
	/// the @@readPaths.
	Q_PROPERTY(QString entry READ entry WRITE setEntry NOTIFY entryChanged);
	/// Files and directories the worker can read and execute, at the same paths.
	Q_PROPERTY(QList<QString> readPaths READ readPaths WRITE setReadPaths NOTIFY readPathsChanged);
	/// Existing directories the worker can read and write, at the same paths.
	/// Files in them cannot be executed, and named pipes cannot be made in them, where
	/// Landlock is available.
	///
	/// A path given in @@readPaths, @@mounts or here can be inside one of these, or inside
	/// @@home. The worker does not start if a part of it below the outer one is a link: a
	/// worker could have put it there to be shown what it leads to. Otherwise a path can be a
	/// link, if that does not lead through a link inside one of these either.
	Q_PROPERTY(QList<QString> writePaths READ writePaths WRITE setWritePaths NOTIFY writePathsChanged);
	/// Cameras the worker can use, by their device nodes: `["/dev/video0"]`. Only character
	/// devices named `/dev/video` or `/dev/media` with a number are taken, and with anything
	/// else in the list the worker does not start. One that is not plugged in when the worker
	/// starts is left out.
	Q_PROPERTY(QList<QString> devicePaths READ devicePaths WRITE setDevicePaths NOTIFY devicePathsChanged);
	/// Files and directories shown to the worker read only at a path other than their own,
	/// as a list of `{ source, target }`. The target must not be inside another path the
	/// worker has. @@entry may name a file under a target.
	///
	/// A config's modules resolve from the directory of its entry, so this is how a worker
	/// gets a root made of directories that are apart on the host:
	/// ```qml
	/// mounts: [
	///   { source: Quickshell.shellPath("worker/shell.qml"), target: "/app/shell.qml" },
	///   { source: Quickshell.shellPath("Widgets"), target: "/app/Widgets" },
	/// ]
	/// entry: "/app/shell.qml"
	/// ```
	Q_PROPERTY(QVariantList mounts READ mounts WRITE setMounts NOTIFY mountsChanged);
	/// If the worker shares the host's network. Defaults to false, which leaves it with
	/// an empty network namespace.
	///
	/// > [!WARNING] This is all of the network, including services listening on localhost.
	Q_PROPERTY(bool network READ network WRITE setNetwork NOTIFY networkChanged);
	/// If the worker renders on the GPU the shell draws with. Defaults to true.
	///
	/// The worker then gets that GPU's render node, and the shell samples the buffers it
	/// renders instead of copying them. This is what makes a worker as fast and as light as
	/// the shell's own UI, and it puts the GPU driver within the worker's reach: a worker that
	/// can exploit the driver is no longer confined. Set it to false for code that needs
	/// the stronger boundary more than the speed.
	///
	/// Without a render node, or if the shell's renderer cannot sample foreign buffers,
	/// the worker renders with OpenGL on the CPU whatever this is: see @@gpuActive.
	Q_PROPERTY(bool gpu READ gpu WRITE setGpu NOTIFY gpuChanged);
	/// If the running worker renders on the GPU.
	Q_PROPERTY(bool gpuActive READ gpuActive NOTIFY gpuActiveChanged);
	/// How many programs run that were asked for with `detached` and `tracked`, see
	/// @@SandboxRequest.spawn().
	Q_PROPERTY(int trackedPrograms READ trackedPrograms NOTIFY trackedProgramsChanged);
	/// Render with Qt Quick's software backend instead of OpenGL. It starts faster
	/// and uses less memory, and cannot draw shader effects. Defaults to false.
	Q_PROPERTY(bool softwareRenderer READ softwareRenderer WRITE setSoftwareRenderer NOTIFY softwareRendererChanged);
	/// A directory of the host that is the worker's home directory, for what it writes
	/// there to last. Empty, the default, for a home that is gone when the worker stops.
	/// The worker sees it at the path of the real home directory, of which it sees nothing
	/// but fonts and icons either way.
	Q_PROPERTY(QString home READ home WRITE setHome NOTIFY homeChanged);
	/// Hosts the worker may reach over HTTPS while it has no network of its own, such as
	/// `["api.example.com", "*.cdn.example.com"]`. `*` alone is every public host.
	/// Has no effect with @@network set.
	///
	/// The worker's requests, `XMLHttpRequest` and `Image` sources included, go through the
	/// shell, which only connects them to a listed name, on port 443, at a public address.
	/// The shell does not see what is sent: the connection is TLS from end to end. Anything
	/// else a worker tries to reach fails as it does without this.
	///
	/// Needs dux-qt-runtime built with the network feature.
	Q_PROPERTY(QList<QString> networkHosts READ networkHosts WRITE setNetworkHosts NOTIFY networkHostsChanged);
	/// If the worker's @@Quickshell.Io.Process objects and
	/// @@Quickshell.Quickshell.execDetached() ask the shell to run the program instead of
	/// starting it inside the sandbox. Defaults to false, which runs them confined with the
	/// worker: they see what the worker sees.
	///
	/// With this set, each one arrives as a @@request(s) named `process` and runs only if
	/// the handler answers it with @@SandboxRequest.spawn().
	Q_PROPERTY(bool hostProcesses READ hostProcesses WRITE setHostProcesses NOTIFY hostProcessesChanged);
	/// With @@hostProcesses, the programs that are asked of the shell, by name:
	/// `["notify-send", "wl-copy"]`. A command whose program is not one of them starts
	/// inside the sandbox, confined with the worker. A program given with a path is known by
	/// its file name. Empty, the default, asks the shell for every command.
	///
	/// An entry can be a program and its first argument, such as `"dms ipc"`. Only commands
	/// that start with both are asked of the shell then, and any other use of the program
	/// runs the one inside the sandbox.
	///
	/// Scripts and programs inside the sandbox reach them too, if they are installed on the
	/// host. Something else is in the place of each there, first on the `PATH` and, for
	/// entries without an argument, at its path in `/usr/bin`, `/bin` and `/usr/local/bin`. It
	/// arrives as the same `process` request, and passes on the input, output, signals and exit
	/// code of the program the shell runs. The files such a command names are the host's, not the
	/// sandbox's.
	Q_PROPERTY(QList<QString> hostPrograms READ hostPrograms WRITE setHostPrograms NOTIFY hostProgramsChanged);
	/// If the worker may put windows of its own on the screens, as a
	/// @@Quickshell.PanelWindow or a @@Quickshell.Wayland.WlrLayershell: panels, overlays,
	/// and what else is not shown inside a @@SandboxSurface. Defaults to false.
	///
	/// The shell shows each in a layer-shell window of its own, on the screen, in the layer,
	/// at the edges and with the keyboard focus the worker asks for, and the worker sees the
	/// shell's screens by their names and sizes. A worker has eight such windows at most.
	/// Such a window can cover the screen and take every key typed while it is open, so
	/// this is for workers that are trusted with that.
	///
	/// Only in a Wayland session. On X11 the worker gets none of these windows.
	Q_PROPERTY(bool layerSurfaces READ layerSurfaces WRITE setLayerSurfaces NOTIFY layerSurfacesChanged);
	/// Something of the shell's own to draw on every window the worker has through
	/// @@layerSurfaces, and with that set on every popup it opens, such as a badge that says
	/// whose window it is. Null, the default, for nothing.
	///
	/// Each such window gets one instance, inside the shell's window and above everything
	/// the worker draws there: the worker can neither cover nor remove it. It takes no pointer
	/// input from the worker's window unless it is made to, and then only where the worker's
	/// window takes input. These properties of the instance are set, if it has them:
	/// - `keyboard`: If any of the worker's panels and overlays asks for the keyboard, for
	///   every key typed or once it is clicked, or it has a floating window. A `bool` that is the same on all of the
	///   worker's windows, as one can show a prompt for what is typed into another, and
	///   that follows what the worker asks for.
	/// - `atBottom`: If the top of the window may be off the screen. A `bool`. Draw the mark
	///   at the bottom as well as at the top while it is true.
	/// - `window`: The shell's window the instance is in.
	///
	/// The top centre of a window is where a mark is seen. The worker cannot move it off the
	/// screen: its windows are no larger than the screen, margins below zero or past the
	/// opposite edge are cut off, its windows together keep no more than a quarter of the
	/// screen's width or height free for themselves, and its popups are kept on the screen.
	/// What is left is a window nearly as high as the screen that is not held to its top.
	/// The panels of others can push that one up, which is when `atBottom` is true.
	///
	/// ```qml
	/// layerMark: Rectangle {
	///   required property bool keyboard
	///   visible: keyboard
	///   anchors.top: parent.top
	///   anchors.horizontalCenter: parent.horizontalCenter
	///   width: label.implicitWidth + 16
	///   height: label.implicitHeight + 8
	///   color: "#c00000"
	///
	///   Text {
	///     id: label
	///     anchors.centerIn: parent
	///     color: "white"
	///     text: "Plugin window"
	///   }
	/// }
	/// ```
	Q_PROPERTY(QQmlComponent* layerMark READ layerMark WRITE setLayerMark NOTIFY layerMarkChanged);
	/// Shows nothing of the windows the worker has through @@layerSurfaces, and gives them no
	/// input, until it is false again. Its popups are closed and it can open none. Defaults to
	/// false.
	///
	/// A worker's window can lie over one of the shell's, in a higher layer or opened later,
	/// and let clicks through to it. This is for while the shell asks the user something that
	/// is not to be covered. Windows the worker has among the user's own stay: they are below.
	Q_PROPERTY(bool windowsHidden READ windowsHidden WRITE setWindowsHidden NOTIFY windowsHiddenChanged);
	/// If the worker's @@Quickshell.Io.IpcHandler targets can be called through the shell's
	/// IPC, as `qs ipc call <target> <function>`. Defaults to false.
	///
	/// A target of the shell's own with the same name is the one that is called. A call into
	/// a worker does not wait for it, so it returns nothing, and a worker's properties and
	/// signals are not reachable.
	Q_PROPERTY(bool ipcTargets READ ipcTargets WRITE setIpcTargets NOTIFY ipcTargetsChanged);
	/// Target names a worker with @@ipcTargets cannot have. Empty by default.
	///
	/// The shell's own targets win over a worker's only once they exist. This keeps the name
	/// of one that is made later, or is disabled for now, from being taken by a worker in
	/// the meantime. A change applies to the targets a worker lists from then on.
	Q_PROPERTY(QList<QString> reservedIpcTargets READ reservedIpcTargets WRITE setReservedIpcTargets NOTIFY reservedIpcTargetsChanged);
	/// Megabytes of memory the worker and everything it starts may use together, or 0 for no
	/// limit. Defaults to 1024. Going over it ends the worker. With less than about 42 GB of
	/// memory the system can need a lower limit, about 380 with 16 GB, for the user's other
	/// programs to still be able to wait for files. That one holds with 0 too.
	///
	/// The limit holds for the sandbox as a whole where @@limitsEnforced is true. Elsewhere it
	/// only caps the worker's own heap, and a worker that means to can use more.
	Q_PROPERTY(int memoryLimit READ memoryLimit WRITE setMemoryLimit NOTIFY memoryLimitChanged);
	/// Data handed to the worker, readable there as @@SandboxHost.context. Changes are sent
	/// while the worker runs.
	Q_PROPERTY(QJsonObject context READ context WRITE setContext NOTIFY contextChanged);
	/// If the worker should be running. Setting it starts or stops the worker; it turns false
	/// when the worker exits or fails to start.
	///
	/// Changes to the other properties apply the next time the worker starts.
	Q_PROPERTY(bool running READ isRunning WRITE setRunning NOTIFY runningChanged);
	/// The process id of the worker's bubblewrap, which everything in the sandbox runs under.
	/// 0 if the worker is not running.
	Q_PROPERTY(qint64 processId READ processId NOTIFY processIdChanged);
	/// If the worker has confined itself and loaded its entry.
	Q_PROPERTY(bool ready READ isReady NOTIFY readyChanged);
	/// Why the worker last failed to start or stopped unexpectedly. Empty if it did not.
	Q_PROPERTY(QString error READ error NOTIFY errorChanged);
	/// If sandboxed workers can run on this system.
	Q_PROPERTY(bool available READ isAvailable CONSTANT);
	/// Why sandboxed workers cannot run on this system. Empty if they can.
	Q_PROPERTY(QString unavailableReason READ unavailableReason CONSTANT);
	/// If workers run in a scope of the user's systemd, which limits the memory of a sandbox
	/// as a whole and the number of processes in it. False where no user systemd is running.
	Q_PROPERTY(bool limitsEnforced READ limitsEnforced CONSTANT);
	// clang-format on

public:
	explicit Sandbox(QObject* parent = nullptr);
	~Sandbox() override;
	Q_DISABLE_COPY_MOVE(Sandbox);

	// Later than the worker of the configuration before is stopped.
	void onPostReload() override;
	// Its worker and that of the old one would write to the same files.
	[[nodiscard]] bool waitsForOldGeneration() const override { return true; }

	/// Send a message to the worker, received as @@SandboxHost.message(s).
	Q_INVOKABLE void send(const QString& name, const QJsonValue& data = QJsonValue());

	[[nodiscard]] QString entry() const { return this->mEntry; }
	void setEntry(const QString& entry);

	[[nodiscard]] QList<QString> readPaths() const { return this->mReadPaths; }
	void setReadPaths(const QList<QString>& paths);

	[[nodiscard]] QList<QString> writePaths() const { return this->mWritePaths; }
	void setWritePaths(const QList<QString>& paths);

	[[nodiscard]] QList<QString> devicePaths() const { return this->mDevicePaths; }
	void setDevicePaths(const QList<QString>& paths);

	[[nodiscard]] QVariantList mounts() const { return this->mMounts; }
	void setMounts(const QVariantList& mounts);

	[[nodiscard]] bool network() const { return this->mNetwork; }
	void setNetwork(bool network);

	[[nodiscard]] bool gpu() const { return this->mGpu; }
	void setGpu(bool gpu);
	[[nodiscard]] bool gpuActive() const { return this->mGpuActive; }
	[[nodiscard]] int trackedPrograms() const {
		return static_cast<int>(this->detachedProcesses.size());
	}

	[[nodiscard]] bool softwareRenderer() const { return this->mSoftwareRenderer; }
	void setSoftwareRenderer(bool softwareRenderer);

	[[nodiscard]] QString home() const { return this->mHome; }
	void setHome(const QString& home);

	[[nodiscard]] QList<QString> networkHosts() const { return this->mNetworkHosts; }
	void setNetworkHosts(const QList<QString>& hosts);

	[[nodiscard]] bool hostProcesses() const { return this->mHostProcesses; }
	[[nodiscard]] bool layerSurfaces() const { return this->mLayerSurfaces; }
	void setLayerSurfaces(bool layerSurfaces);

	[[nodiscard]] bool windowsHidden() const { return this->mWindowsHidden; }
	void setWindowsHidden(bool windowsHidden);

	[[nodiscard]] QList<QString> hostPrograms() const { return this->mHostPrograms; }
	void setHostPrograms(const QList<QString>& programs);
	void setHostProcesses(bool hostProcesses);

	[[nodiscard]] QQmlComponent* layerMark() const { return this->mLayerMark; }
	void setLayerMark(QQmlComponent* layerMark);

	[[nodiscard]] bool ipcTargets() const { return this->mIpcTargets; }
	void setIpcTargets(bool ipcTargets);

	[[nodiscard]] QList<QString> reservedIpcTargets() const { return this->mReservedIpcTargets; }
	void setReservedIpcTargets(const QList<QString>& targets);

	[[nodiscard]] int memoryLimit() const { return this->mMemoryLimit; }
	void setMemoryLimit(int memoryLimit);

	[[nodiscard]] QJsonObject context() const { return this->mContext; }
	void setContext(const QJsonObject& context);

	// Also while it waits for the one before to be gone.
	[[nodiscard]] bool isRunning() const { return this->process || this->waiting; }
	[[nodiscard]] qint64 processId() const { return this->process ? this->process->processId() : 0; }
	void setRunning(bool running);

	[[nodiscard]] bool isReady() const { return this->mReady; }
	[[nodiscard]] QString error() const { return this->mError; }

	[[nodiscard]] static bool isAvailable();
	[[nodiscard]] static QString unavailableReason();
	[[nodiscard]] static bool limitsEnforced();

	// Null while the worker is not connected.
	[[nodiscard]] ClientSession* session() const { return this->mSession; }

	void finishRequest(qint64 id, bool ok, const QJsonValue& result, const QString& error);
	void setRemoteTargets(const QJsonArray& list);
	// Empty when the process was started and the request is answered as it ends.
	QString spawn(qint64 id, const QJsonValue& asked, const QVariantMap& options, bool& detached);

signals:
	/// The worker called @@SandboxHost.call(). Check the request against what this worker is
	/// allowed, then answer it.
	void request(qs::sandbox::SandboxRequest* request);
	/// The worker sent a message with @@SandboxHost.send().
	void message(const QString& name, const QJsonValue& data);
	/// The user copied text in one of the worker's windows. It is not on the user's clipboard
	/// until the shell puts it there, by whatever means it has: on Wayland a client without
	/// the keyboard focus cannot set @@Quickshell.Quickshell.clipboardText.
	///
	/// The text is what the worker says it is, 64 KiB at most. This comes no more than twice a
	/// second, and only while the worker answers a click or a key it was given less than five
	/// seconds ago.
	void clipboardCopied(const QString& text);
	/// The worker ended without being stopped by @@running. @@error says why.
	void exited(int exitCode);

	void entryChanged();
	void readPathsChanged();
	void writePathsChanged();
	void devicePathsChanged();
	void mountsChanged();
	void networkChanged();
	void softwareRendererChanged();
	void homeChanged();
	void gpuChanged();
	void gpuActiveChanged();
	void trackedProgramsChanged();
	void networkHostsChanged();
	void hostProcessesChanged();
	void hostProgramsChanged();
	void layerSurfacesChanged();
	void layerMarkChanged();
	void windowsHiddenChanged();
	void ipcTargetsChanged();
	void reservedIpcTargetsChanged();
	void memoryLimitChanged();
	void contextChanged();
	void runningChanged();
	void processIdChanged();
	void readyChanged();
	void errorChanged();
	void sessionChanged();

private slots:
	void onHostProcessFinished(
	    qint64 id,
	    qint32 exitCode,
	    bool crashed,
	    bool timedOut,
	    const QString& error
	);
	void onMessage(const QJsonObject& message);
	void onChannelClosed();
	void onProcessFinished(int exitCode, QProcess::ExitStatus status);
	void onProcessError(QProcess::ProcessError error);
	void onOutput();
	// Starts the worker if it is to run and does not yet.
	void start();
	void onSessionDisconnected();
	void sendContext();

private:
	// With an exit code the worker has ended by itself.
	void stop(const QString& error = QString(), std::optional<int> exitCode = std::nullopt);
	// If one that was stopped still runs, which can write to what this one is given. Calls
	// start() once it is gone.
	[[nodiscard]] bool waitsForOthers();
	// Files of the host that the worker is given, and those of them that it can write to.
	[[nodiscard]] QList<QString> givenPaths() const;
	[[nodiscard]] QList<QString> writtenPaths() const;
	// Reads once. False if there was nothing to read.
	bool readOutput();
	void logLine(const QByteArray& line);
	void closeOutput();
	void stopSoon(const QString& error);
	[[nodiscard]] QString logLabel() const;
	[[nodiscard]] qsizetype pendingBytes() const;
	// A message for a process that waits for the shell to start it.
	void
	onEarlyProcessMessage(SandboxRequest* request, const QString& type, const QJsonObject& message);
	// Why a call is refused without asking the shell's handler, empty if it is not.
	[[nodiscard]] QString refusal(const QString& name, const QJsonValue& args) const;
	void setError(const QString& error);
	// Bytes of input that one of its programs may leave unread, with what the others do.
	[[nodiscard]] qint64 inputRoom(const HostProcess* process) const;

	QString mEntry;
	QList<QString> mReadPaths;
	QList<QString> mWritePaths;
	QList<QString> mDevicePaths;
	QVariantList mMounts;
	bool mNetwork = false;
	bool mSoftwareRenderer = false;
	QString mHome;
	bool mGpu = true;
	bool mGpuActive = false;
	QList<QString> mNetworkHosts;
	bool mHostProcesses = false;
	QList<QString> mHostPrograms;
	bool mLayerSurfaces = false;
	bool mWindowsHidden = false;
	QPointer<QQmlComponent> mLayerMark;
	bool mIpcTargets = false;
	QList<QString> mReservedIpcTargets;
	int mMemoryLimit = 1024;
	QJsonObject mContext;
	bool targetRunning = false;
	// For one that was stopped to be gone.
	bool waiting = false;
	// The worker of `process` was started, and has one.
	bool hadProcessId = false;
	// While all are told that the worker is gone.
	bool stopping = false;
	bool mReady = false;
	bool contextQueued = false;
	QString mError;

	// What the running worker was started with.
	bool startedHostProcesses = false;
	QList<QString> startedHostPrograms;

	QProcess* process = nullptr;
	Channel* channel = nullptr;
	ClientSession* mSession = nullptr;
	// What was sent before the worker was there to send it to.
	QList<QJsonObject> early;
	QList<QString> startedWrites;

	// A pipe the worker prints to. QProcess would read all there is into the shell's memory.
	int outputFd = -1;
	QSocketNotifier* outputNotifier = nullptr;
	QTimer outputPause;
	QByteArray outputBuffer;
	QElapsedTimer outputWindow;
	qsizetype outputBytes = 0;
	// Of the room in the log, which comes back slowly.
	QElapsedTimer logAge;
	qsizetype logUsed = 0;
	bool logFull = false;
	QHash<qint64, SandboxRequest*> requests;
	QHash<qint64, HostProcess*> processes;
	// The ones the worker let go of when it started them.
	QList<HostProcess*> detachedProcesses;
	// Of programs with no ties to the worker, but with files of it.
	QList<std::weak_ptr<WorkerFiles>> lentFiles;
	NetProxy* proxy = nullptr;
	// The worker's files, once it runs.
	WorkerRoot root;
	bool rootTaken = false;
};

} // namespace qs::sandbox
