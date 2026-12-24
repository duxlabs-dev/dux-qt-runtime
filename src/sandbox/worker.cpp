#include "worker.hpp"
#include <cerrno>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <utility>

#include <fcntl.h>
#include <netinet/in.h>
#include <private/qv4engine_p.h>
#include <qbytearray.h>
#include <qcontainerfwd.h>
#include <qcoreapplication.h>
#include <qfile.h>
#include <qjsengine.h>
#include <qjsonarray.h>
#include <qjsonobject.h>
#include <qjsonvalue.h>
#include <qjsvalue.h>
#include <qlist.h>
#include <qlogging.h>
#include <qloggingcategory.h>
#include <qobject.h>
#include <qqml.h>
#include <qqmlcontext.h>
#include <qqmlengine.h>
#include <qset.h>
#include <qstring.h>
#include <qtenvironmentvariables.h>
#include <qtmetamacros.h>
#include <qtypes.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <unistd.h>

#include "../core/generation.hpp"
#include "../core/logcat.hpp"
#include "../io/ipc.hpp"
#include "../io/ipchandler.hpp"
#include "../io/processcore.hpp"
#include "channel.hpp"
#include "confine.hpp"
#include "launcher.hpp"

#ifdef QS_SANDBOX_PROXY
#include <qnetworkproxy.h>

#include "../core/common.hpp"
#include "netproxy.hpp"
#endif

namespace qs::sandbox {

namespace {
QS_LOGGING_CATEGORY(logWorker, "quickshell.sandbox.host", QtWarningMsg);

// Set by prepareWorker, taken over by the connection once Qt runs.
int CONTROL_FD = -1;                  // NOLINT
QJsonObject* START_CONTEXT = nullptr; // NOLINT
bool HOST_PROCESSES = false;          // NOLINT
// The programs the shell is asked to run. Empty for all of them.
QSet<QString>* HOST_PROGRAMS = nullptr; // NOLINT
// The worker's proxy listener and its port, when the shell lets it reach named hosts.
int PROXY_LISTEN_FD = -1; // NOLINT
int PROXY_PORT = 0;       // NOLINT

QList<QString> stringList(const QJsonValue& value) {
	QList<QString> list;

	for (const auto& entry: value.toArray()) {
		if (entry.isString()) list.append(entry.toString());
	}

	return list;
}

int fail(int fd, const QString& message) {
	Channel::writeBlocking(
	    fd,
	    {
	        {"t", "error"},
	        {"message", message},
	    }
	);

	return 70;
}
} // namespace

namespace {

// A listening socket on the worker's own loopback, on a port the kernel picks.
int proxyListener(int& port) {
	const auto fd = socket(AF_INET, SOCK_STREAM, 0);
	if (fd == -1) return -1;

	sockaddr_in address = {};
	address.sin_family = AF_INET;
	address.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
	socklen_t size = sizeof(address);

	// NOLINTBEGIN (cppcoreguidelines-pro-type-reinterpret-cast)
	if (bind(fd, reinterpret_cast<sockaddr*>(&address), size) == -1 || listen(fd, 32) == -1
	    || getsockname(fd, reinterpret_cast<sockaddr*>(&address), &size) == -1)
	{
		close(fd);
		return -1;
	}
	// NOLINTEND

	port = ntohs(address.sin_port);
	return fd;
}

// Hands the configuration to the image that replaces this one.
int configFd(const QJsonObject& config) {
	const auto fd = memfd_create("dux-qt-runtime-worker", 0);
	if (fd == -1) return -1;

	if (!Channel::writeBlocking(fd, config) || lseek(fd, 0, SEEK_SET) == -1) {
		close(fd);
		return -1;
	}

	return fd;
}

// Starts the program over inside the Landlock domain, with the configuration on a third fd.
// Only returns if that failed.
void reexec(int configFd) {
	auto cmdline = QFile("/proc/self/cmdline");
	if (!cmdline.open(QFile::ReadOnly)) return;

	auto arguments = cmdline.readAll().split('\0');
	if (!arguments.isEmpty() && arguments.last().isEmpty()) arguments.removeLast();
	arguments.append(QByteArray::number(configFd));

	QList<char*> argv;
	for (auto& argument: arguments) argv.append(argument.data());
	argv.append(nullptr);

	execv("/proc/self/exe", argv.data());
}

} // namespace

int prepareWorker(int argc, char** argv, QString& entry) {
	if (argc != 4 && argc != 5) return 64;

	auto controlFd = atoi(argv[2]); // NOLINT
	auto waylandFd = atoi(argv[3]); // NOLINT
	if (controlFd < 3 || waylandFd < 3 || fcntl(controlFd, F_GETFD) == -1
	    || fcntl(waylandFd, F_GETFD) == -1)
	{
		return 64;
	}

	// With a fifth argument this image was started by the one that applied Landlock.
	const auto restarted = argc == 5;
	auto sourceFd = restarted ? atoi(argv[4]) : controlFd; // NOLINT

	QJsonObject config;
	if (!Channel::readBlocking(sourceFd, config) || config.value("t").toString() != "config") {
		return 64;
	}

	if (restarted) close(sourceFd);

	entry = config.value("entry").toString();
	if (entry.isEmpty()) return fail(controlFd, QStringLiteral("no entry given"));

	// Bound before the worker loses the right to, and kept across the restart below.
	if (config.value("proxy").toBool() && !restarted) {
		auto port = 0;
		const auto listener = proxyListener(port);

		if (listener == -1) {
			return fail(controlFd, QStringLiteral("could not listen for the worker's own connections"));
		}

		config.insert("proxyListenFd", listener);
		config.insert("proxyPort", port);
	}

	PROXY_LISTEN_FD = config.value("proxyListenFd").toInt(-1);
	PROXY_PORT = config.value("proxyPort").toInt();

	const Confinement confinement = {
	    .readPaths = stringList(config.value("readPaths")),
	    .writePaths = stringList(config.value("writePaths")),
	    .fifoPaths = stringList(config.value("fifoPaths")),
	    .network = config.value("network").toBool(),
	    .proxyPort = PROXY_PORT,
	    .memoryLimit = config.value("memoryLimit").toInt(),
	    .taskLimit = config.value("taskLimit").toInt(),
	};

	QString error;

	if (!restarted) {
		auto landlockAbi = 0;

		if (!confineFiles(confinement, landlockAbi, error)) {
			return fail(controlFd, QStringLiteral("could not confine the worker: %1").arg(error));
		}

		config.insert("landlock", landlockAbi);

		// Landlock holds for this thread and what it starts from here on. A host with a runtime
		// of its own, like Go's, already has other threads, which would stay outside of it.
		// Starting the program again puts every thread inside.
		if (landlockAbi > 0 && threadCount() > 1) {
			const auto fd = configFd(config);
			if (fd != -1) reexec(fd);

			return fail(
			    controlFd,
			    QStringLiteral("could not restart the worker inside its sandbox: %1")
			        .arg(QString::fromLocal8Bit(strerror(errno))) // NOLINT(concurrency-mt-unsafe)
			);
		}
	}

	if (!confineSyscalls(confinement, error)) {
		return fail(controlFd, QStringLiteral("could not confine the worker: %1").arg(error));
	}

	// Nothing the worker later starts gets the shell's connection, or the worker's end of the
	// proxy, which had to last through the restart above.
	fcntl(controlFd, F_SETFD, FD_CLOEXEC);

	if (PROXY_LISTEN_FD != -1) {
		fcntl(PROXY_LISTEN_FD, F_SETFD, FD_CLOEXEC);
		fcntl(WORKER_PROXY_FD, F_SETFD, FD_CLOEXEC);
	}

	const auto runtimeDir = config.value("runtimeDir").toString();
	if (!runtimeDir.isEmpty()) {
		mkdir(QFile::encodeName(runtimeDir).constData(), 0700);
		qputenv("XDG_RUNTIME_DIR", QFile::encodeName(runtimeDir));
	}

	Channel::writeBlocking(
	    controlFd,
	    {
	        {"t", "hello"},
	        {"landlock", config.value("landlock").toInt()},
	    }
	);

	CONTROL_FD = controlFd;
	HOST_PROCESSES = config.value("hostProcesses").toBool();
	const auto programs = stringList(config.value("hostPrograms"));
	HOST_PROGRAMS = new QSet<QString>(programs.begin(), programs.end());
	START_CONTEXT = new QJsonObject(config.value("context").toObject());
	return 0;
}

void workerStarted() {
	auto* connection = WorkerConnection::instance();
	if (!connection || PROXY_LISTEN_FD == -1) return;

#ifdef QS_SANDBOX_PROXY
	new NetRelay(PROXY_LISTEN_FD, WORKER_PROXY_FD, connection);

	// What the worker starts inside the sandbox reaches the same hosts the same way, if it
	// goes by these. Nothing else leaves the sandbox either way.
	const auto proxy = QByteArray("http://127.0.0.1:") + QByteArray::number(PROXY_PORT);

	for (const auto* name: {"HTTPS_PROXY", "https_proxy"}) {
		qputenv(name, proxy);
		qs::Common::INITIAL_ENVIRONMENT.insert(name, proxy);
	}

	QNetworkProxy::setApplicationProxy(QNetworkProxy(
	    QNetworkProxy::HttpProxy,
	    QStringLiteral("127.0.0.1"),
	    static_cast<quint16>(PROXY_PORT)
	));
#endif
}

void workerLoaded() {
	auto* connection = WorkerConnection::instance();
	if (connection) connection->send({{"t", "ready"}});
}

WorkerConnection* WorkerConnection::instance() {
	static WorkerConnection* instance = nullptr; // NOLINT

	if (!instance && CONTROL_FD != -1) {
		const auto context = START_CONTEXT ? *START_CONTEXT : QJsonObject();
		delete START_CONTEXT;
		START_CONTEXT = nullptr;

		instance = new WorkerConnection(CONTROL_FD, context);
		CONTROL_FD = -1;
	}

	return instance;
}

WorkerConnection::WorkerConnection(int fd, QJsonObject context)
    : QObject(QCoreApplication::instance())
    , channel(new Channel(fd, this))
    , mContext(std::move(context)) {
	QObject::connect(this->channel, &Channel::message, this, &WorkerConnection::onMessage);
	QObject::connect(this->channel, &Channel::closed, this, &WorkerConnection::onClosed);
	if (HOST_PROCESSES) qs::io::process::ProcessRelay::set(this);

	// The worker has no IPC server. Its handlers are reached through the shell's, if it lets them.
	qs::io::ipc::IpcHandlerRegistry::targetsChanged =
	    [this](const QVector<qs::io::ipc::WireTargetDefinition>& targets) {
		    QJsonArray list;

		    for (const auto& target: targets) {
			    QJsonArray functions;

			    for (const auto& function: target.functions) {
				    QJsonArray arguments;
				    for (const auto& [name, type]: function.arguments) arguments.append(name + ": " + type);

				    functions.append(QJsonObject({
				        {"name", function.name},
				        {"returns", function.returnType},
				        {"arguments", arguments},
				    }));
			    }

			    list.append(QJsonObject({{"name", target.name}, {"functions", functions}}));
		    }

		    this->send({{"t", "ipc.targets"}, {"targets", list}});
	    };
}

namespace {
QString refusal(const QString& error) {
	return error.isEmpty() ? QStringLiteral("refused") : error;
}

QJsonObject processArgs(const qs::io::process::ProcessContext& context) {
	QJsonArray command;
	for (const auto& argument: context.command) command.append(argument);

	QJsonObject environment;
	for (auto it = context.environment.begin(); it != context.environment.end(); ++it) {
		if (!it.value().isValid()) continue;
		environment.insert(it.key(), it.value().isNull() ? QJsonValue() : it.value().toString());
	}

	return {
	    {"command", command},
	    {"environment", environment},
	    {"clearEnvironment", context.clearEnvironment},
	    {"workingDirectory", context.workingDirectory},
	};
}

// The files of the QML code a command comes from, the nearest first. Several plugins can share
// a worker, and the shell names the one that asks. It is the worker's word and no more.
//
// Code that starts processes for others can say whose one is, in a property `callers` of its
// Process that lists their files.
QJsonArray callers(const QObject* owner) {
	QJsonArray files;

	const auto add = [&](const QString& file) {
		if (!file.isEmpty() && files.size() < 16 && !files.contains(file)) files.append(file);
	};

	if (owner) {
		for (const auto& file: owner->property("callers").toStringList()) add(file);
	}

	auto* generation = EngineGeneration::currentGeneration();
	if (generation && generation->engine) {
		for (const auto& frame: generation->engine->handle()->stackTrace(16)) add(frame.source);
	}

	// One that starts by itself has no code running, only the file it is written in.
	for (const auto* object = owner; object; object = object->parent()) {
		if (const auto* context = qmlContext(object)) add(context->baseUrl().toString());
	}

	return files;
}
} // namespace

qint64 WorkerConnection::start(
    ProcessRelay::Listener* listener,
    const qs::io::process::ProcessContext& context,
    ProcessRelay::Streams streams
) {
	const auto id = this->nextCallId();
	this->processes.insert(id, listener);

	auto args = processArgs(context);
	args.insert("stdout", streams.stdoutWanted);
	args.insert("stderr", streams.stderrWanted);
	args.insert("stdin", streams.stdinWanted);
	args.insert("files", callers(listener->relayOwner()));

	this->send({
	    {"t", "call"},
	    {"id", id},
	    {"name", "process"},
	    {"args", args},
	});

	return id;
}

bool WorkerConnection::relays(const QList<QString>& command) const {
	if (!HOST_PROGRAMS || HOST_PROGRAMS->isEmpty()) return true;
	if (command.isEmpty()) return false;

	// A file anywhere else is the plugin's own, whatever its name, and runs in here.
	static const auto systemDirs = QList<QString> {"", "/usr/bin/", "/bin/", "/usr/local/bin/"};
	const auto& program = command.first();
	const auto name = program.lastIndexOf('/') + 1;
	return systemDirs.contains(program.first(name)) && HOST_PROGRAMS->contains(program.sliced(name));
}

void WorkerConnection::startDetached(const qs::io::process::ProcessContext& context) {
	auto args = processArgs(context);
	args.insert("detached", true);
	args.insert("files", callers(nullptr));

	this->send({
	    {"t", "call"},
	    {"id", this->nextCallId()},
	    {"name", "process"},
	    {"args", args},
	});
}

void WorkerConnection::write(qint64 handle, const QByteArray& data) {
	if (!this->processes.contains(handle)) return;

	this->send({
	    {"t", "proc.in"},
	    {"id", handle},
	    {"data", QString::fromLatin1(data.toBase64())},
	});
}

void WorkerConnection::closeInput(qint64 handle) {
	if (this->processes.contains(handle)) this->send({{"t", "proc.eof"}, {"id", handle}});
}

void WorkerConnection::signal(qint64 handle, qint32 signal) {
	if (!this->processes.contains(handle)) return;
	this->send({{"t", "proc.signal"}, {"id", handle}, {"signal", signal}});
}

void WorkerConnection::forget(qint64 handle) {
	const auto it = this->processes.find(handle);
	if (it == this->processes.end()) return;
	*it = nullptr;
	this->send({{"t", "proc.forget"}, {"id", handle}});
}

void WorkerConnection::send(const QJsonObject& message) { this->channel->send(message); }

void WorkerConnection::onMessage(const QJsonObject& message) {
	const auto type = message.value("t").toString();

	if (type == "context") {
		this->mContext = message.value("data").toObject();
		emit this->contextChanged();
	} else if (type == "message") {
		emit this->message(message.value("name").toString(), message.value("data"));
	} else if (type == "ipc.call") {
		auto* generation = EngineGeneration::currentGeneration();
		if (!generation) return;

		QVector<QString> arguments;
		for (const auto& argument: message.value("arguments").toArray()) {
			arguments.append(argument.toString());
		}

		auto* registry = qs::io::ipc::IpcHandlerRegistry::forGeneration(generation);
		const auto target = message.value("target").toString();
		const auto function = message.value("function").toString();

		if (!registry->callString(target, function, arguments)) {
			qCWarning(logWorker).noquote() << "IPC call did not fit" << target + "." + function;
		}
	} else if (type == "proc.started" || type == "proc.out") {
		auto* listener = this->processes.value(message.value("id").toInteger(-1));
		if (!listener) return;

		if (type == "proc.started") {
			listener->relayStarted(message.value("pid").toInteger());
		} else {
			listener->relayOutput(
			    message.value("stream").toInt() == 2,
			    QByteArray::fromBase64(message.value("data").toString().toLatin1())
			);
		}
	} else if (type == "reply") {
		const auto id = message.value("id").toInteger(-1);

		if (const auto it = this->processes.find(id); it != this->processes.end()) {
			auto* listener = *it;
			this->processes.erase(it);
			if (!listener) return;

			const auto result = message.value("result").toObject();
			const auto ok = message.value("ok").toBool();

			listener->relayFinished(
			    result.value("exitCode").toInt(),
			    result.value("crashed").toBool() || result.value("timedOut").toBool(),
			    ok ? QString() : refusal(message.value("error").toString())
			);

			return;
		}

		emit this->reply(
		    message.value("id").toInteger(-1),
		    message.value("ok").toBool(),
		    message.value("result"),
		    message.value("error").toString()
		);
	}
}

void WorkerConnection::onClosed() {
	// Without the shell there is nothing to draw to and nothing to ask.
	qCInfo(logWorker) << "The shell closed the connection, exiting.";
	QCoreApplication::exit(0);
}

SandboxHost::SandboxHost(QObject* parent): QObject(parent) {
	auto* connection = WorkerConnection::instance();
	if (!connection) return;

	QObject::connect(
	    connection,
	    &WorkerConnection::contextChanged,
	    this,
	    &SandboxHost::contextChanged
	);

	QObject::connect(connection, &WorkerConnection::message, this, &SandboxHost::message);
	QObject::connect(connection, &WorkerConnection::reply, this, &SandboxHost::onReply);
}

bool SandboxHost::isConnected() { return WorkerConnection::instance() != nullptr; }

QJsonObject SandboxHost::context() {
	auto* connection = WorkerConnection::instance();
	return connection ? connection->context() : QJsonObject();
}

void SandboxHost::call(const QString& name, const QJsonValue& args, const QJSValue& callback) {
	auto* connection = WorkerConnection::instance();

	if (!connection) {
		if (callback.isCallable()) {
			QJSValue(callback).call({QJSValue(), QJSValue(QStringLiteral("not in a sandbox"))});
		}

		return;
	}

	auto id = connection->nextCallId();
	if (callback.isCallable()) this->callbacks.insert(id, callback);

	connection->send({
	    {"t", "call"},
	    {"id", id},
	    {"name", name},
	    {"args", args},
	});
}

void SandboxHost::send(const QString& name, const QJsonValue& data) {
	auto* connection = WorkerConnection::instance();
	if (!connection) return;

	connection->send({
	    {"t", "message"},
	    {"name", name},
	    {"data", data},
	});
}

void SandboxHost::onReply(qint64 id, bool ok, const QJsonValue& result, const QString& error) {
	const auto callback = this->callbacks.take(id);
	if (!callback.isCallable()) return;

	auto* engine = qjsEngine(this);
	if (!engine) return;

	const auto value = ok ? engine->toScriptValue(result) : QJSValue();
	const auto failure =
	    ok ? QJSValue() : QJSValue(error.isEmpty() ? QStringLiteral("failed") : error);
	const auto returned = callback.call({value, failure});

	if (returned.isError()) {
		qCWarning(logWorker).noquote()
		    << "Error in a SandboxHost.call callback:" << returned.toString();
	}
}

} // namespace qs::sandbox
