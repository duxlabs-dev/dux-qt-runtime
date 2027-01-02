#include "sandbox.hpp"
#include <algorithm>
#include <array>
#include <cerrno>
#include <csignal> // NOLINT
#include <cstdio>
#include <memory>
#include <optional>
#include <utility>

#include <fcntl.h>
#include <qalgorithms.h>
#include <qbytearray.h>
#include <qcontainerfwd.h>
#include <qdir.h>
#include <qfile.h>
#include <qfileinfo.h>
#include <qguiapplication.h>
#include <qjsonarray.h>
#include <qjsonobject.h>
#include <qjsonvalue.h>
#include <qlist.h>
#include <qlogging.h>
#include <qloggingcategory.h>
#include <qminmax.h>
#include <qnamespace.h>
#include <qobject.h>
#include <qpointer.h>
#include <qprocess.h>
#include <qqmlcomponent.h>
#include <qqmlinfo.h>
#include <qregularexpression.h>
#include <qsocketnotifier.h>
#include <qstring.h>
#include <qtclasshelpermacros.h>
#include <qtimer.h>
#include <qtmetamacros.h>
#include <qtypes.h>
#include <qvariant.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/syscall.h>
#include <unistd.h>

#include "../core/logcat.hpp"
#include "../core/reload.hpp"
#include "../io/ipc.hpp"
#include "../io/ipchandler.hpp"
#include "channel.hpp"
#include "compositor.hpp"
#include "hostprocess.hpp"
#include "launcher.hpp"
#include "layerhost.hpp"
#include "workerfiles.hpp"

#ifdef QS_SANDBOX_PROXY
#include "netproxy.hpp"
#endif

namespace qs::sandbox {

namespace {
QS_LOGGING_CATEGORY(logSandbox, "quickshell.sandbox", QtWarningMsg);
QS_LOGGING_CATEGORY(logWorker, "quickshell.sandbox.worker", QtInfoMsg);

constexpr qsizetype MAX_PENDING_REQUESTS = 256;
// Of all requests that wait for an answer, which the shell holds in its own memory.
constexpr qsizetype MAX_PENDING_BYTES = static_cast<qsizetype>(8) * 1024 * 1024;
constexpr qsizetype MAX_PROCESSES = 64;
constexpr qsizetype MAX_IPC_TARGETS = 16;
constexpr qsizetype MAX_IPC_FUNCTIONS = 64;
constexpr qsizetype MAX_ARGUMENTS = 4096;
constexpr qsizetype MAX_NAME_LENGTH = 128;
constexpr qsizetype MAX_LOG_LINE = 2048;
// What a worker may send the shell, and have it log, before it is taken to be flooding.
constexpr qsizetype MAX_BYTES_PER_SECOND = static_cast<qsizetype>(16) * 1024 * 1024;
constexpr int MAX_MESSAGES_PER_SECOND = 4000;
// What it prints is read no faster than this, and waits in its pipe.
constexpr qsizetype MAX_OUTPUT_PER_SECOND = static_cast<qsizetype>(4) * 1024 * 1024;
// What a worker can have logged at once, and how much of that it gets back. Each line takes this
// much more of it than its text.
constexpr qsizetype LOG_ROOM = static_cast<qsizetype>(1024) * 1024;
constexpr qsizetype LOG_BACK_PER_SECOND = 512;
constexpr qsizetype LOG_LINE = 128;
// It is logged again once there is this much room.
constexpr qsizetype LOG_ENOUGH = static_cast<qsizetype>(64) * 1024;
// What all programs of a worker together leave unread of their input.
constexpr qint64 MAX_UNREAD_INPUT = 32LL * 1024 * 1024;
constexpr qsizetype MAX_EARLY_MESSAGES = 256;

QJsonArray toJson(const QList<QString>& list) {
	QJsonArray array;
	for (const auto& entry: list) array.append(entry);
	return array;
}

QList<QString> toStrings(const QJsonArray& array) {
	QList<QString> list;
	for (const auto& entry: array) list.append(entry.toString());
	return list;
}

// What a worker says, without the characters that a terminal acts on: they could change what the
// shell printed, or set the clipboard.
QString printable(const QString& text) {
	QString shown;

	for (const auto c: text) {
		if (c.category() != QChar::Other_Control || c == QChar(u'\t')) shown += c;
		else shown += QStringLiteral("\\x%1").arg(static_cast<uint>(c.unicode()), 2, 16, QChar(u'0'));
	}

	return shown;
}

// If one of them is the other, or in it.
bool overlap(const QString& a, const QString& b) {
	const auto within = [](const QString& path, const QString& directory) {
		return path == directory || directory == "/" || path.startsWith(directory + '/');
	};

	return within(a, b) || within(b, a);
}

// The first process in the sandbox. The system ends it a moment after bubblewrap, and it is only
// gone once all others in there are.
int openFirstProcess(qint64 bwrap) {
	QFile file(QStringLiteral("/proc/%1/task/%1/children").arg(bwrap));
	if (!file.open(QFile::ReadOnly)) return -1;
	const auto children = file.readAll();
	const auto pid = children.left(children.indexOf(' ')).toInt();
	return pid < 1 ? -1 : static_cast<int>(syscall(SYS_pidfd_open, pid, 0)); // NOLINT
}

// A worker that was stopped, until nothing of it runs any more. It deletes itself then.
class EndingWorker: public QObject {
public:
	// Kills it.
	EndingWorker(QProcess* process, QList<QString> writes): writes(std::move(writes)) {
		EndingWorker::all().append(this);

		if (const auto fd = openFirstProcess(process->processId()); fd != -1) {
			this->running++;
			auto* notifier = new QSocketNotifier(fd, QSocketNotifier::Read, this);

			QObject::connect(notifier, &QSocketNotifier::activated, this, [this, notifier, fd] {
				notifier->setEnabled(false);
				::close(fd);
				this->ended();
			});
		}

		QObject::connect(process, &QProcess::finished, this, [this] { this->ended(); });
		process->kill();
	}

	~EndingWorker() override { EndingWorker::all().removeOne(this); }
	Q_DISABLE_COPY_MOVE(EndingWorker);

	static QList<EndingWorker*>& all() {
		static QList<EndingWorker*> workers;
		return workers;
	}

	[[nodiscard]] bool canWriteTo(const QList<QString>& paths) const {
		return std::ranges::any_of(this->writes, [&](const QString& written) {
			return std::ranges::any_of(paths, [&](const auto& path) { return overlap(written, path); });
		});
	}

private:
	void ended() {
		if (--this->running == 0) this->deleteLater();
	}

	int running = 1;
	QList<QString> writes;
};

// In the child, between fork and exec.
bool provideProgram() {
	const auto fd = memfd_create("dux-qt-worker", 0);
	if (fd == -1) return false;

	const auto program = Launcher::program();
	if (write(fd, program.data(), program.size()) != program.size()) return false;
	return lseek(fd, 0, SEEK_SET) == 0 && dup2(fd, WORKER_PROGRAM_FD) != -1;
}
} // namespace

SandboxRequest::SandboxRequest(
    Sandbox* sandbox,
    qint64 id,
    QString name,
    QJsonValue args,
    qsizetype size
)
    : QObject(sandbox)
    , sandbox(sandbox)
    , id(id)
    , mName(std::move(name))
    , mArgs(std::move(args))
    , mSize(size) {}

void SandboxRequest::reply(const QJsonValue& result) { this->finish(true, result, QString()); }
void SandboxRequest::fail(const QString& error) { this->finish(false, QJsonValue(), error); }
void SandboxRequest::hold() { this->mHeld = true; }

void SandboxRequest::spawn(const QVariantMap& options) {
	if (!this->mPending || !this->sandbox) return;

	if (this->mName != "process") {
		qmlWarning(this) << "Only a `process` request can be answered with spawn().";
		return;
	}

	auto detached = false;
	const auto error = this->sandbox->spawn(this->id, this->mArgs, options, detached);

	if (!error.isEmpty()) this->fail(error);
	else if (detached) this->reply(QJsonObject({{"detached", true}}));
	else this->mHeld = true;
}

void SandboxRequest::passInput(HostProcess* process, qint64 room) {
	if (!this->input.isEmpty()) process->write(this->input, room);
	if (this->inputEnded) process->closeInput();
	this->input.clear();
}

void SandboxRequest::finish(bool ok, const QJsonValue& result, const QString& error) {
	if (!this->mPending) return;
	this->mPending = false;
	if (this->sandbox) this->sandbox->finishRequest(this->id, ok, result, error);
	this->deleteLater();
	// Last, as who hears of it can have another worker started.
	emit this->pendingChanged();
}

Sandbox::Sandbox(QObject* parent): PostReloadHook(parent) {
	this->outputPause.setSingleShot(true);

	QObject::connect(&this->outputPause, &QTimer::timeout, this, [this] {
		if (this->outputFd != -1) this->outputNotifier->setEnabled(true);
	});
}

Sandbox::~Sandbox() {
	// Nothing starts it again.
	this->isPostReload = false;
	this->stop();
}

void Sandbox::onPostReload() { this->start(); }

bool Sandbox::isAvailable() { return Launcher::unavailableReason().isEmpty(); }
bool Sandbox::limitsEnforced() { return Launcher::limitsEnforced(); }
QString Sandbox::unavailableReason() { return Launcher::unavailableReason(); }

void Sandbox::setEntry(const QString& entry) {
	if (entry == this->mEntry) return;
	this->mEntry = entry;
	emit this->entryChanged();
}

void Sandbox::setReadPaths(const QList<QString>& paths) {
	if (paths == this->mReadPaths) return;
	this->mReadPaths = paths;
	emit this->readPathsChanged();
}

void Sandbox::setWritePaths(const QList<QString>& paths) {
	if (paths == this->mWritePaths) return;
	this->mWritePaths = paths;
	emit this->writePathsChanged();
}

void Sandbox::setDevicePaths(const QList<QString>& paths) {
	if (paths == this->mDevicePaths) return;
	this->mDevicePaths = paths;
	emit this->devicePathsChanged();
}

void Sandbox::setMounts(const QVariantList& mounts) {
	if (mounts == this->mMounts) return;
	this->mMounts = mounts;
	emit this->mountsChanged();
}

void Sandbox::setNetwork(bool network) {
	if (network == this->mNetwork) return;
	this->mNetwork = network;
	emit this->networkChanged();
}

void Sandbox::setGpu(bool gpu) {
	if (gpu == this->mGpu) return;
	this->mGpu = gpu;
	emit this->gpuChanged();
}

void Sandbox::setSoftwareRenderer(bool softwareRenderer) {
	if (softwareRenderer == this->mSoftwareRenderer) return;
	this->mSoftwareRenderer = softwareRenderer;
	emit this->softwareRendererChanged();
}

void Sandbox::setHome(const QString& home) {
	if (home == this->mHome) return;
	this->mHome = home;
	emit this->homeChanged();
}

void Sandbox::setNetworkHosts(const QList<QString>& hosts) {
	if (hosts == this->mNetworkHosts) return;
	this->mNetworkHosts = hosts;
	emit this->networkHostsChanged();
}

void Sandbox::setHostProcesses(bool hostProcesses) {
	if (hostProcesses == this->mHostProcesses) return;
	this->mHostProcesses = hostProcesses;
	emit this->hostProcessesChanged();
}

void Sandbox::setLayerSurfaces(bool layerSurfaces) {
	if (layerSurfaces == this->mLayerSurfaces) return;
	this->mLayerSurfaces = layerSurfaces;
	emit this->layerSurfacesChanged();
}

void Sandbox::setLayerMark(QQmlComponent* layerMark) {
	if (layerMark == this->mLayerMark) return;
	this->mLayerMark = layerMark;
	emit this->layerMarkChanged();
}

void Sandbox::setWindowsHidden(bool windowsHidden) {
	if (windowsHidden == this->mWindowsHidden) return;
	this->mWindowsHidden = windowsHidden;
	if (this->mSession) this->mSession->setWindowsHidden(windowsHidden);
	emit this->windowsHiddenChanged();
}

void Sandbox::setHostPrograms(const QList<QString>& programs) {
	if (programs == this->mHostPrograms) return;
	this->mHostPrograms = programs;
	emit this->hostProgramsChanged();
}

void Sandbox::setIpcTargets(bool ipcTargets) {
	if (ipcTargets == this->mIpcTargets) return;
	this->mIpcTargets = ipcTargets;
	if (!ipcTargets) qs::io::ipc::IpcRemoteTargets::remove(this);
	emit this->ipcTargetsChanged();
}

void Sandbox::setReservedIpcTargets(const QList<QString>& targets) {
	if (targets == this->mReservedIpcTargets) return;
	this->mReservedIpcTargets = targets;
	emit this->reservedIpcTargetsChanged();
}

void Sandbox::setMemoryLimit(int memoryLimit) {
	if (memoryLimit == this->mMemoryLimit) return;
	this->mMemoryLimit = memoryLimit;
	emit this->memoryLimitChanged();
}

void Sandbox::setContext(const QJsonObject& context) {
	if (context == this->mContext) return;
	this->mContext = context;
	emit this->contextChanged();

	if (!this->channel || this->contextQueued) return;
	this->contextQueued = true;
	QMetaObject::invokeMethod(this, &Sandbox::sendContext, Qt::QueuedConnection);
}

void Sandbox::sendContext() {
	this->contextQueued = false;
	if (!this->channel) return;

	this->channel->send({
	    {"t", "context"},
	    {"data", this->mContext},
	});
}

void Sandbox::setRunning(bool running) {
	if (!running) {
		this->stop();
		return;
	}

	this->targetRunning = true;
	this->start();
}

void Sandbox::setError(const QString& error) {
	if (error == this->mError) return;
	this->mError = error;
	emit this->errorChanged();
}

// By their place and by where that leads, as either can be in the way of the other.
QList<QString> Sandbox::writtenPaths() const {
	QList<QString> paths;

	for (const auto& path: this->mWritePaths + QList({this->mHome})) {
		if (path.isEmpty()) continue;
		paths.append(QDir::cleanPath(path));
		const auto target = QFileInfo(path).canonicalFilePath();
		if (!target.isEmpty() && target != paths.last()) paths.append(target);
	}

	return paths;
}

QList<QString> Sandbox::givenPaths() const {
	auto paths = this->writtenPaths();
	auto read = this->mReadPaths;
	auto entryMounted = false;

	for (const auto& mount: this->mMounts) {
		const auto map = mount.toMap();
		read.append(map.value("source").toString());
		const auto target = map.value("target").toString();
		entryMounted = entryMounted || this->mEntry == target || this->mEntry.startsWith(target + '/');
	}

	// The folder of the entry is the worker's to read as well.
	if (!entryMounted) read.append({this->mEntry, QFileInfo(this->mEntry).absolutePath()});

	for (const auto& path: read) {
		if (path.isEmpty()) continue;
		paths.append(QDir::cleanPath(path));
		const auto target = QFileInfo(path).canonicalFilePath();
		if (!target.isEmpty() && target != paths.last()) paths.append(target);
	}

	return paths;
}

// What is checked of these paths has to hold until the worker sees them, and two workers are not
// to write to the same home.
bool Sandbox::waitsForOthers() {
	if (EndingWorker::all().isEmpty()) return false;
	const auto paths = this->givenPaths();

	for (auto* ending: std::as_const(EndingWorker::all())) {
		if (!ending->canWriteTo(paths)) continue;
		QObject::connect(ending, &QObject::destroyed, this, &Sandbox::start, Qt::UniqueConnection);
		return true;
	}

	return false;
}

void Sandbox::start() {
	if (this->process || this->stopping || !this->targetRunning || !this->isPostReload) return;

	if (this->waitsForOthers()) {
		if (this->waiting) return;
		this->waiting = true;
		emit this->runningChanged();
		return;
	}

	const auto wasWaiting = std::exchange(this->waiting, false);

	QList<LaunchMount> mounts;

	for (const auto& entry: this->mMounts) {
		const auto map = entry.toMap();
		mounts.append(
		    {.source = map.value("source").toString(), .target = map.value("target").toString()}
		);
	}

	// Qt Quick's software backend draws without a GPU by definition.
	const auto renderNode =
	    this->mGpu && !this->mSoftwareRenderer ? Compositor::instance()->gpuRenderNode() : QString();

#ifdef QS_SANDBOX_PROXY
	const auto proxied = !this->mNetwork && !this->mNetworkHosts.isEmpty();
#else
	const auto proxied = false;

	if (!this->mNetwork && !this->mNetworkHosts.isEmpty()) {
		qmlWarning(this) << "networkHosts needs dux-qt-runtime built with the network feature.";
	}
#endif

	const auto layerSurfaces = this->mLayerSurfaces && QGuiApplication::platformName() != "xcb";

	if (this->mLayerSurfaces && !layerSurfaces) {
		qmlWarning(this) << "layerSurfaces needs a Wayland session. The worker gets no windows.";
	}

	const LaunchRequest request = {
	    .entry = this->mEntry,
	    .readPaths = this->mReadPaths,
	    .writePaths = this->mWritePaths,
	    .mounts = mounts,
	    .devicePaths = this->mDevicePaths,
	    .network = this->mNetwork,
	    .proxy = proxied,
	    .softwareRenderer = this->mSoftwareRenderer,
	    .home = this->mHome,
	    .renderNode = renderNode,
	    .memoryLimit = this->mMemoryLimit,
	    .hostPrograms = this->mHostProcesses ? this->mHostPrograms : QList<QString>(),
	};

	LaunchPlan plan;
	QString error;

	const auto failStart = [&, this](const QString& reason) {
		qmlWarning(this) << "Could not start the sandboxed worker: " << reason;
		this->targetRunning = false;
		this->early.clear();
		this->setError(reason);
		// Unless who heard of the error has it running by now.
		if (!this->isRunning()) emit this->runningChanged();
	};

	if (!Launcher::plan(request, plan, error)) {
		failStart(error);
		return;
	}

	std::array<int, 2> control {};
	std::array<int, 2> wayland {};

	if (socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0, control.data()) == -1) {
		failStart(QStringLiteral("could not create the control socket"));
		return;
	}

	if (socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0, wayland.data()) == -1) {
		close(control.at(0));
		close(control.at(1));
		failStart(QStringLiteral("could not create the display socket"));
		return;
	}

	// Takes the fd whether or not it succeeds.
	auto* session = ClientSession::create(wayland.at(0), this);

	if (!session) {
		close(control.at(0));
		close(control.at(1));
		close(wayland.at(1));
		failStart(QStringLiteral("could not create the display connection"));
		return;
	}

	std::array<int, 2> proxy = {-1, -1};

	if (proxied && socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0, proxy.data()) == -1) {
		close(control.at(0));
		close(control.at(1));
		close(wayland.at(1));
		session->deleteLater();
		failStart(QStringLiteral("could not create the proxy socket"));
		return;
	}

	std::array<int, 2> output = {-1, -1};

	if (pipe2(output.data(), O_CLOEXEC) == -1) {
		for (const auto fd: {control.at(0), control.at(1), wayland.at(1), proxy.at(0), proxy.at(1)}) {
			if (fd != -1) close(fd);
		}

		session->deleteLater();
		failStart(QStringLiteral("could not create the pipe for its output"));
		return;
	}

	fcntl(output.at(0), F_SETFL, O_NONBLOCK); // NOLINT(*-vararg)

	session->setDefaultScale(qGuiApp->devicePixelRatio());
	session->setGpu(!renderNode.isEmpty());
	session->setLayerSurfaces(layerSurfaces);
	session->setWindowsHidden(this->mWindowsHidden);
	if (layerSurfaces) new LayerHost(session, this, this->mLayerMark);

	auto* process = new QProcess(this);
	process->setProgram(plan.program);
	process->setArguments(plan.arguments);
	process->setProcessChannelMode(QProcess::MergedChannels);
	process->setStandardOutputFile(QStringLiteral("/proc/self/fd/%1").arg(output.at(1)));
	process->setStandardInputFile(QProcess::nullDevice());

	// The worker's ends land on fixed numbers; everything else this process has open is closed.
	const auto controlFd = control.at(1);
	const auto waylandFd = wayland.at(1);
	const auto proxyFd = proxy.at(1);

	process->setChildProcessModifier([controlFd, waylandFd, proxyFd] {
		const auto controlTmp = fcntl(controlFd, F_DUPFD, 16);
		const auto waylandTmp = fcntl(waylandFd, F_DUPFD, 16);
		const auto proxyTmp = proxyFd == -1 ? -1 : fcntl(proxyFd, F_DUPFD, 16);
		if (controlTmp == -1 || waylandTmp == -1 || (proxyFd != -1 && proxyTmp == -1)) _exit(126);
		if (dup2(controlTmp, WORKER_CONTROL_FD) == -1) _exit(126);
		if (dup2(waylandTmp, WORKER_WAYLAND_FD) == -1) _exit(126);
		if (!provideProgram()) _exit(126);
		if (proxyTmp != -1 && dup2(proxyTmp, WORKER_PROXY_FD) == -1) _exit(126);
	});

	QProcess::UnixProcessParameters parameters;
	parameters.flags = QProcess::UnixProcessFlag::CloseFileDescriptors;
	parameters.lowestFileDescriptorToClose = (proxied ? WORKER_PROXY_FD : WORKER_PROGRAM_FD) + 1;
	process->setUnixProcessParameters(parameters);

	QObject::connect(process, &QProcess::finished, this, &Sandbox::onProcessFinished);
	QObject::connect(process, &QProcess::errorOccurred, this, &Sandbox::onProcessError);

	this->outputFd = output.at(0);
	this->outputNotifier = new QSocketNotifier(output.at(0), QSocketNotifier::Read, this);
	QObject::connect(this->outputNotifier, &QSocketNotifier::activated, this, &Sandbox::onOutput);
	this->logUsed = 0;
	this->logFull = false;
	this->logAge.start();

	this->process = process;
	this->mSession = session;
	this->channel = new Channel(control.at(0), this);
	this->channel->setReceiveLimit(MAX_BYTES_PER_SECOND, MAX_MESSAGES_PER_SECOND);
	this->startedHostProcesses = this->mHostProcesses;
	this->startedHostPrograms = this->mHostPrograms;
	this->startedWrites = this->writtenPaths();

	QObject::connect(this->channel, &Channel::message, this, &Sandbox::onMessage);
	QObject::connect(this->channel, &Channel::closed, this, &Sandbox::onChannelClosed);

	QObject::connect(session, &ClientSession::textCopied, this, &Sandbox::clipboardCopied);

	QObject::connect(
	    session,
	    &ClientSession::disconnected,
	    this,
	    &Sandbox::onSessionDisconnected,
	    Qt::QueuedConnection
	);

	qCDebug(logSandbox) << "Starting worker:" << plan.program << plan.arguments;
	process->start();

	close(control.at(1));
	close(wayland.at(1));
	close(output.at(1));
	if (proxied) close(proxy.at(1));

	// start() reports a failed fork before it returns, and everything is stopped by now.
	if (this->process != process) {
		if (proxied) close(proxy.at(0));
		return;
	}

	this->hadProcessId = true;

#ifdef QS_SANDBOX_PROXY
	if (proxied) {
		this->proxy = new NetProxy(proxy.at(0), this->mNetworkHosts, this);
	}
#endif

	const auto sent = this->channel->send({
	    {"t", "config"},
	    {"entry", this->mEntry},
	    {"readPaths", toJson(plan.readPaths)},
	    {"dataPaths", toJson(plan.dataPaths)},
	    {"writePaths", toJson(plan.writePaths)},
	    {"fifoPaths", toJson(plan.fifoPaths)},
	    {"network", this->mNetwork},
	    {"memoryLimit", this->mMemoryLimit},
	    // Where no systemd scope counts its processes, the worker limits itself.
	    {"taskLimit", Launcher::limitsEnforced() ? 0 : Launcher::MAX_TASKS},
	    {"hostProcesses", this->mHostProcesses},
	    {"hostPrograms", toJson(this->mHostPrograms)},
	    {"proxy", proxied},
	    {"runtimeDir", plan.runtimeDir},
	    {"context", this->mContext},
	});

	if (!sent) {
		this->stop(QStringLiteral("its context is too large to be sent"));
		return;
	}

	for (const auto& message: std::exchange(this->early, {})) this->channel->send(message);

	this->mGpuActive = !renderNode.isEmpty();
	this->setError(QString());

	// Only now that all of it is there, as who hears of one can stop this worker, which tells of the
	// rest, and start another.
	const auto stillRuns = [this, process] { return this->process == process; };
	if (stillRuns()) emit this->sessionChanged();
	if (stillRuns() && this->mGpuActive) emit this->gpuActiveChanged();
	if (stillRuns()) emit this->processIdChanged();
	if (stillRuns() && !wasWaiting) emit this->runningChanged();
}

void Sandbox::stop(const QString& error, std::optional<int> exitCode) {
	this->targetRunning = false;
	this->early.clear();

	if (!this->process) {
		if (std::exchange(this->waiting, false)) emit this->runningChanged();
		return;
	}

	auto* process = this->process;
	this->process = nullptr;

	QObject::disconnect(process, nullptr, this, nullptr);

	if (process->state() != QProcess::NotRunning) {
		// Killing bubblewrap takes the worker's pid namespace, and everything in it, with it.
		QObject::connect(process, &QProcess::finished, process, &QObject::deleteLater);
		process->setParent(nullptr);
		new EndingWorker(process, this->startedWrites);
	} else {
		process->deleteLater();
	}

	for (auto* request: std::as_const(this->requests)) {
		request->abandon();
		request->deleteLater();
	}

	this->requests.clear();

#ifdef QS_SANDBOX_PROXY
	delete this->proxy;
	this->proxy = nullptr;
#endif

	qs::io::ipc::IpcRemoteTargets::remove(this);

	// Each process that still runs is asked to end.
	qDeleteAll(this->processes);
	this->processes.clear();
	const auto hadTracked = !this->detachedProcesses.isEmpty();
	qDeleteAll(this->detachedProcesses);
	this->detachedProcesses.clear();
	this->lentFiles.clear();

	// Both may be in the middle of delivering the event that led here.
	QObject::disconnect(this->channel, nullptr, this, nullptr);
	this->channel->close();
	this->channel->deleteLater();
	this->channel = nullptr;
	this->contextQueued = false;
	this->closeOutput();

	this->root.close();
	this->rootTaken = false;

	auto* session = this->mSession;
	this->mSession = nullptr;
	QObject::disconnect(session, nullptr, this, nullptr);
	session->deleteLater();

	const auto wasReady = std::exchange(this->mReady, false);
	const auto wasGpuActive = std::exchange(this->mGpuActive, false);

	// From here on something may want it to run again, which waits until all have heard of this end.
	this->stopping = true;

	if (!error.isEmpty()) {
		qmlWarning(this) << "Sandboxed worker stopped: " << error;
		this->setError(error);
	}

	emit this->sessionChanged();
	if (hadTracked) emit this->trackedProgramsChanged();
	if (wasReady) emit this->readyChanged();
	if (wasGpuActive) emit this->gpuActiveChanged();
	if (std::exchange(this->hadProcessId, false)) emit this->processIdChanged();
	emit this->runningChanged();
	if (exitCode) emit this->exited(*exitCode);
	this->stopping = false;
	this->start();
}

void Sandbox::onProcessFinished(int exitCode, QProcess::ExitStatus status) {
	const auto* process = this->process;
	while (this->readOutput()) {}
	if (!this->outputBuffer.isEmpty()) this->logLine(this->outputBuffer);

	// What it said last, such as why it could not start.
	this->channel->receiveRest();
	// Who heard of that may have stopped it.
	if (this->process != process) return;

	QString error;
	if (status == QProcess::CrashExit) error = QStringLiteral("the worker crashed");
	else if (exitCode != 0) error = QStringLiteral("the worker exited with code %1").arg(exitCode);

	// A worker that reported why it could not start has the better message.
	if (!this->mError.isEmpty()) error = this->mError;

	this->stop(error, exitCode);
}

void Sandbox::onProcessError(QProcess::ProcessError error) {
	if (error != QProcess::FailedToStart) return;
	this->stop(QStringLiteral("bubblewrap failed to start"), -1);
}

// A lost connection usually means the process is on its way out, and its exit status and
// last output say more than the connection does.
void Sandbox::stopSoon(const QString& error) {
	if (!this->process) return;

	// Not compared by address alone, which the process of the next worker can have.
	QTimer::singleShot(500, this, [this, error, process = QPointer(this->process)] {
		if (process && this->process == process) this->stop(error, -1);
	});
}

void Sandbox::onChannelClosed() {
	this->stopSoon(QStringLiteral("the worker closed its connection to the shell"));
}

void Sandbox::onSessionDisconnected() {
	if (!this->mSession || this->mSession->client()) return;
	this->stopSoon(QStringLiteral("the worker's display connection was closed"));
}

// What the worker's output is logged under: the object's name if it has one.
QString Sandbox::logLabel() const {
	const auto name = this->objectName();
	return name.isEmpty() ? QFileInfo(this->mEntry).fileName() : name;
}

void Sandbox::closeOutput() {
	if (this->outputFd == -1) return;
	this->outputPause.stop();
	this->outputNotifier->setEnabled(false);
	this->outputNotifier->deleteLater();
	this->outputNotifier = nullptr;
	::close(this->outputFd);
	this->outputFd = -1;
	this->outputBuffer.clear();
}

void Sandbox::onOutput() { this->readOutput(); }

bool Sandbox::readOutput() {
	if (this->outputFd == -1) return false;
	std::array<char, 65536> chunk {};
	const auto count = ::read(this->outputFd, chunk.data(), chunk.size());
	if (count == -1 && errno == EINTR) return true;

	if (count <= 0) {
		if (count == 0) this->outputNotifier->setEnabled(false);
		return false;
	}

	if (!this->outputWindow.isValid() || this->outputWindow.elapsed() >= 1000) {
		this->outputWindow.start();
		this->outputBytes = 0;
	}

	this->outputBytes += count;

	if (this->outputBytes > MAX_OUTPUT_PER_SECOND) {
		this->outputNotifier->setEnabled(false);
		this->outputPause.start(static_cast<int>(qMax(1, 1000 - this->outputWindow.elapsed())));
	}

	if (const auto seconds = this->logAge.elapsed() / 1000; seconds > 0) {
		this->logAge.start();
		this->logUsed = qMax<qsizetype>(0, this->logUsed - seconds * LOG_BACK_PER_SECOND);
	}

	this->logFull = this->logFull && this->logUsed > LOG_ROOM - LOG_ENOUGH;
	if (this->logFull) return true;
	this->outputBuffer.append(chunk.data(), count);
	qsizetype from = 0;

	while (!this->logFull) {
		const auto end = this->outputBuffer.indexOf('\n', from);
		const auto length = (end == -1 ? this->outputBuffer.size() : end) - from;
		if (end == -1 && length < MAX_LOG_LINE) break;
		this->logLine(this->outputBuffer.sliced(from, qMin(length, MAX_LOG_LINE)));
		// The rest of a long one is left out.
		from += end == -1 ? MAX_LOG_LINE : length + 1;
	}

	if (this->logFull) this->outputBuffer.clear();
	else this->outputBuffer.remove(0, from);
	return true;
}

void Sandbox::logLine(const QByteArray& line) {
	if (this->logFull) return;
	auto text = printable(QString::fromUtf8(line));
	this->logUsed += text.size() + LOG_LINE;
	this->logFull = this->logUsed > LOG_ROOM;
	if (this->logFull) text = QStringLiteral("output dropped, as it prints too much");
	qCInfo(logWorker).noquote() << this->logLabel() + ":" << text;
}

qsizetype Sandbox::pendingBytes() const {
	qsizetype bytes = 0;
	for (const auto* request: this->requests) bytes += request->size();
	return bytes;
}

qint64 Sandbox::inputRoom(const HostProcess* process) const {
	auto room = MAX_UNREAD_INPUT;

	for (const auto* other: this->processes) {
		if (other != process) room -= other->backlog();
	}

	return room;
}

QString Sandbox::refusal(const QString& name, const QJsonValue& args) const {
	const auto bytes = this->pendingBytes() + this->channel->messageSize();

	if (this->requests.size() >= MAX_PENDING_REQUESTS || bytes > MAX_PENDING_BYTES) {
		return QStringLiteral("too many pending requests");
	}

	// The worker keeps to these by itself, unless its code makes the call directly.
	if (name == "process") {
		const auto command = toStrings(args.toObject().value("command").toArray());

		if (!this->startedHostProcesses || !Launcher::isHostProgram(this->startedHostPrograms, command))
		{
			return QStringLiteral("not a program the shell runs for this worker");
		}
	}

	return QString();
}

void Sandbox::onEarlyProcessMessage(
    SandboxRequest* request,
    const QString& type,
    const QJsonObject& message
) {
	// NOLINTNEXTLINE(misc-include-cleaner)
	static const QList<int> ending = {SIGHUP, SIGINT, SIGTERM, SIGKILL};

	if (type == "proc.in") {
		request->addInput(QByteArray::fromBase64(message.value("data").toString().toLatin1()));
		if (this->pendingBytes() > MAX_PENDING_BYTES) request->fail(QStringLiteral("too much input"));
	} else if (type == "proc.eof") {
		request->endInput();
	} else if (type == "proc.forget" || ending.contains(message.value("signal").toInt())) {
		request->fail(QStringLiteral("stopped before it was started"));
	}
}

void Sandbox::onMessage(const QJsonObject& message) {
	const auto type = message.value("t").toString();

	if (type == "call") {
		const auto id = message.value("id").toInteger(-1);
		const auto name = message.value("name").toString();

		if (id < 0 || name.isEmpty() || name.size() > MAX_NAME_LENGTH || this->requests.contains(id)) {
			this->stop(QStringLiteral("the worker sent a malformed call"), -1);
			return;
		}

		const auto args = message.value("args");
		const auto refused = this->refusal(name, args);

		if (!refused.isEmpty()) {
			this->finishRequest(id, false, QJsonValue(), refused);
			return;
		}

		QPointer<SandboxRequest> const request =
		    new SandboxRequest(this, id, name, args, this->channel->messageSize());
		this->requests.insert(id, request);
		emit this->request(request);

		if (request && request->isPending() && !request->isHeld()) {
			request->fail(QStringLiteral("not handled"));
		}

		return;
	}

	if (type == "proc.in" || type == "proc.eof" || type == "proc.pause" || type == "proc.signal"
	    || type == "proc.forget")
	{
		const auto id = message.value("id").toInteger(-1);
		auto* process = this->processes.value(id);

		if (!process) {
			auto* request = this->requests.value(id);
			if (request && request->name() == "process") {
				this->onEarlyProcessMessage(request, type, message);
			}

			return;
		}

		if (type == "proc.in") {
			process->write(
			    QByteArray::fromBase64(message.value("data").toString().toLatin1()),
			    this->inputRoom(process)
			);
		} else if (type == "proc.eof") {
			process->closeInput();
		} else if (type == "proc.pause") {
			process->pause(message.value("paused").toBool());
		} else if (type == "proc.signal") {
			process->signal(message.value("signal").toInt());
		} else {
			// The worker dropped its Process. The request stays open until the program is gone.
			process->stop();
		}

		return;
	}

	if (type == "ipc.targets") {
		if (this->mIpcTargets) this->setRemoteTargets(message.value("targets").toArray());
		return;
	}

	if (type == "message") {
		const auto name = message.value("name").toString();
		if (name.isEmpty() || name.size() > MAX_NAME_LENGTH) return;
		emit this->message(name, message.value("data"));
		return;
	}

	if (type == "hello") {
		// The worker sends it before any of its QML runs. A later one changes nothing.
		if (!this->rootTaken) this->root.take(this->process->processId());
		this->rootTaken = true;
		qCDebug(logSandbox) << "Worker confined itself, landlock ABI"
		                    << message.value("landlock").toInt();
		return;
	}

	if (type == "ready") {
		if (this->mReady) return;
		this->mReady = true;
		emit this->readyChanged();
		return;
	}

	if (type == "error") {
		auto lines = message.value("message").toString().left(MAX_LOG_LINE).trimmed().split('\n');
		for (auto& line: lines) line = printable(line);
		// Set in, or they would pass for messages of the shell.
		this->setError(lines.join("\n  "));
		return;
	}
}

QString
Sandbox::spawn(qint64 id, const QJsonValue& asked, const QVariantMap& options, bool& detached) {
	HostProcess::Options process;

	for (const auto& argument: options.value("command").toList()) {
		process.command.append(argument.toString());
	}

	if (process.command.isEmpty() || process.command.first().isEmpty()
	    || process.command.size() > MAX_ARGUMENTS)
	{
		return QStringLiteral("no command to run");
	}

	process.environment = options.value("environment").toMap();
	process.clearEnvironment = options.value("clearEnvironment").toBool();
	process.workingDirectory = options.value("workingDirectory").toString();
	process.timeout = qMax(0, options.value("timeout").toInt());

	const auto tracked = options.value("tracked").toBool();
	detached = options.value("detached").toBool();

	const auto files = options.value("files").toList();
	this->lentFiles.removeIf([](const auto& lent) { return lent.expired(); });

	// One with no ties at all is not counted, as nothing of it is kept.
	if (const auto untied = detached && !tracked; !untied || !files.isEmpty()) {
		if (!untied && !this->channel) return QStringLiteral("the worker stopped");
		const auto running =
		    this->processes.size() + this->detachedProcesses.size() + this->lentFiles.size();
		if (running >= MAX_PROCESSES) return QStringLiteral("too many running processes");
	}

	if (!files.isEmpty()) {
		if (!limits::filesLeft()) return QStringLiteral("the shell has too many files open");
		QString error;
		process.files = WorkerFiles::open(this->root, files, process.command, error);
		if (!process.files) return error;
	}

	if (detached && !tracked) {
		if (!HostProcess::startDetached(process)) {
			return QStringLiteral("the program could not be started");
		}

		if (process.files) this->lentFiles.append(process.files);
		return QString();
	}

	if (!limits::filesLeft()) return QStringLiteral("the shell has too many files open");

	if (detached) {
		// Not among `processes`, whose ids are the worker's to write to and signal. Without the
		// channel nothing of it reaches the worker.
		auto* host = new HostProcess(id, nullptr, this);
		this->detachedProcesses.append(host);

		QObject::connect(host, &HostProcess::finished, this, [this, host] {
			this->detachedProcesses.removeOne(host);
			emit this->trackedProgramsChanged();
			host->deleteLater();
		});

		host->start(process);
		// Who hears of it can stop the worker, and this one with it.
		emit this->trackedProgramsChanged();
		return QString();
	}

	// Which streams to carry is the worker's to say: it only gets less by asking for less.
	const auto streams = asked.toObject();
	process.stdoutWanted = streams.value("stdout").toBool();
	process.stderrWanted = streams.value("stderr").toBool();
	process.stdinWanted = streams.value("stdin").toBool() && options.value("input", true).toBool();

	auto* host = new HostProcess(id, this->channel, this);
	this->processes.insert(id, host);
	QObject::connect(host, &HostProcess::finished, this, &Sandbox::onHostProcessFinished);
	host->start(process);
	// Gone already if the program could not be started.
	if (auto* request = this->requests.value(id)) request->passInput(host, this->inputRoom(host));
	return QString();
}

void Sandbox::onHostProcessFinished(
    qint64 id,
    qint32 exitCode,
    bool crashed,
    bool timedOut,
    const QString& error
) {
	auto* process = this->processes.take(id);
	if (process) process->deleteLater();

	auto* request = this->requests.value(id);
	if (!request) return;

	if (!error.isEmpty()) {
		request->fail(error);
		return;
	}

	request->reply(QJsonObject({
	    {"exitCode", exitCode},
	    {"crashed", crashed},
	    {"timedOut", timedOut},
	}));
}

// What a worker says its IPC targets are, kept to names and sizes that are safe to list.
void Sandbox::setRemoteTargets(const QJsonArray& list) {
	// To the very end: a `$` would let a line break through after the name.
	static const auto name = QRegularExpression(QStringLiteral("^[A-Za-z][A-Za-z0-9_.-]{0,63}\\z"));
	// The name of an argument and of its type, as QML has them.
	static const auto word = QRegularExpression(QStringLiteral("^[A-Za-z_$][A-Za-z0-9_$]{0,63}\\z"));
	QVector<qs::io::ipc::WireTargetDefinition> targets;

	for (const auto& entry: list) {
		if (targets.size() == MAX_IPC_TARGETS) break;

		const auto object = entry.toObject();
		qs::io::ipc::WireTargetDefinition target;
		target.name = object.value("name").toString();
		if (!name.match(target.name).hasMatch()) continue;
		if (this->mReservedIpcTargets.contains(target.name)) continue;

		for (const auto& item: object.value("functions").toArray()) {
			if (target.functions.size() == MAX_IPC_FUNCTIONS) break;

			const auto function = item.toObject();
			qs::io::ipc::WireFunctionDefinition definition;
			definition.name = function.value("name").toString();
			definition.returnType = QStringLiteral("void");
			if (!name.match(definition.name).hasMatch()) continue;

			const auto arguments = function.value("arguments").toArray();
			if (arguments.size() > 10) continue;

			for (const auto& argument: arguments) {
				const auto parts = argument.toString().left(160).split(": ");
				const auto fits = parts.size() == 2 && word.match(parts.at(0)).hasMatch()
				               && word.match(parts.at(1)).hasMatch();

				if (!fits) break;
				definition.arguments.append({parts.at(0), parts.at(1)});
			}

			// Without one of its arguments a function could not be called as it is listed.
			if (definition.arguments.size() != arguments.size()) continue;
			target.functions.append(definition);
		}

		targets.append(target);
	}

	qs::io::ipc::IpcRemoteTargets::set(
	    this,
	    targets,
	    [this](const QString& target, const QString& function, const QVector<QString>& arguments) {
		    if (!this->channel) return;

		    QJsonArray list;
		    for (const auto& argument: arguments) list.append(argument);

		    this->channel->send({
		        {"t", "ipc.call"},
		        {"target", target},
		        {"function", function},
		        {"arguments", list},
		    });
	    }
	);
}

void Sandbox::finishRequest(qint64 id, bool ok, const QJsonValue& result, const QString& error) {
	this->requests.remove(id);

	// Answered some other way while its program runs: the program has no one left to run for.
	if (auto* process = this->processes.take(id)) process->deleteLater();
	if (!this->channel) return;

	QJsonObject reply = {
	    {"t", "reply"},
	    {"id", id},
	    {"ok", ok},
	};

	if (ok) reply.insert("result", result);
	else reply.insert("error", error);

	if (this->channel->send(reply)) return;

	this->channel->send({
	    {"t", "reply"},
	    {"id", id},
	    {"ok", false},
	    {"error", "the answer is too long"},
	});
}

void Sandbox::send(const QString& name, const QJsonValue& data) {
	const QJsonObject message = {
	    {"t", "message"},
	    {"name", name},
	    {"data", data},
	};

	if (this->channel) this->channel->send(message);
	else if (this->targetRunning && this->early.size() < MAX_EARLY_MESSAGES) {
		this->early.append(message);
	}
}

} // namespace qs::sandbox
