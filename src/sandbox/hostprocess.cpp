#include "hostprocess.hpp"
#include <array>
#include <cerrno>
#include <csignal> // NOLINT
#include <cstddef>

#include <fcntl.h>
#include <qbytearray.h>
#include <qjsonobject.h>
#include <qlogging.h>
#include <qloggingcategory.h>
#include <qnamespace.h>
#include <qobject.h>
#include <qprocess.h>
#include <qscopeguard.h>
#include <qsocketnotifier.h>
#include <qstring.h>
#include <qtmetamacros.h>
#include <qtypes.h>
#include <unistd.h>

#include "../core/logcat.hpp"
#include "../io/processcore.hpp"
#include "channel.hpp"

namespace qs::sandbox {

namespace {
QS_LOGGING_CATEGORY(logHostProcess, "quickshell.sandbox.process", QtWarningMsg);

// One message of output, before encoding.
constexpr size_t CHUNK = 48UL * 1024;
// Output waits in the process's pipe while the worker has this much to take.
constexpr qsizetype MAX_QUEUED = static_cast<qsizetype>(1024) * 1024;
// What is still read of a program that is over. Something it left running can keep writing.
constexpr qint64 MAX_REST = 1024LL * 1024;
// What a program does not read of a worker's input before it is stopped.
constexpr qint64 MAX_BACKLOG = 8LL * 1024 * 1024;

void configure(QProcess* process, const HostProcess::Options& options) {
	qs::io::process::setupProcessEnvironment(process, options.clearEnvironment, options.environment);

	if (!options.workingDirectory.isEmpty()) process->setWorkingDirectory(options.workingDirectory);
	process->setProgram(options.command.first());
	process->setArguments(options.command.sliced(1));
}
} // namespace

HostProcess::HostProcess(qint64 id, Channel* channel, QObject* parent)
    : QObject(parent)
    , id(id)
    , channel(channel) {
	this->timeout.setSingleShot(true);
	QObject::connect(&this->timeout, &QTimer::timeout, this, &HostProcess::onTimeout);
}

HostProcess::~HostProcess() {
	for (auto& output: this->outputs) HostProcess::closeOutput(output);
	if (!this->process || this->process->state() == QProcess::NotRunning) return;

	// Deleted once it has ended, without waiting for that here.
	QObject::disconnect(this->process, nullptr, this, nullptr);
	QObject::connect(this->process, &QProcess::finished, this->process, &QObject::deleteLater);
	this->process->setParent(nullptr);
	this->process->kill();
}

QString HostProcess::openOutput(Output& output, int& writeEnd) {
	std::array<int, 2> pipe {};
	if (pipe2(pipe.data(), O_CLOEXEC) == -1) return QString();

	output.fd = pipe.at(0);
	writeEnd = pipe.at(1);
	fcntl(output.fd, F_SETFL, O_NONBLOCK);

	output.notifier = new QSocketNotifier(output.fd, QSocketNotifier::Read, this);
	output.notifier->setEnabled(false);
	QObject::connect(output.notifier, &QSocketNotifier::activated, this, [this, &output] {
		this->read(output);
	});

	return QStringLiteral("/proc/self/fd/%1").arg(writeEnd);
}

void HostProcess::closeOutput(Output& output) {
	if (output.fd == -1) return;
	output.notifier->setEnabled(false);
	::close(output.fd);
	output.fd = -1;
}

void HostProcess::start(const Options& options) {
	this->process = new QProcess(this);
	this->stdinWanted = options.stdinWanted;
	configure(this->process, options);

	// clang-format off
	QObject::connect(this->process, &QProcess::started, this, &HostProcess::onStarted);
	QObject::connect(this->process, &QProcess::finished, this, &HostProcess::onFinished);
	QObject::connect(this->process, &QProcess::errorOccurred, this, &HostProcess::onErrorOccurred);
	// clang-format on

	std::array<int, 2> writeEnds = {-1, -1};
	auto standardOutput = QProcess::nullDevice();
	auto standardError = QProcess::nullDevice();
	if (options.stdoutWanted) {
		standardOutput = this->openOutput(this->outputs.at(0), writeEnds.at(0));
	}
	if (options.stderrWanted) {
		standardError = this->openOutput(this->outputs.at(1), writeEnds.at(1));
	}

	const auto closeWriteEnds = qScopeGuard([&] {
		for (const auto fd: writeEnds) {
			if (fd != -1) ::close(fd);
		}
	});

	if (standardOutput.isEmpty() || standardError.isEmpty()) {
		this->end(QStringLiteral("no pipe for the program's output"));
		return;
	}

	this->process->setStandardOutputFile(standardOutput);
	this->process->setStandardErrorFile(standardError);
	if (!options.stdinWanted) this->process->setStandardInputFile(QProcess::nullDevice());

	if (options.timeout > 0) this->timeout.start(options.timeout);
	this->process->start();
}

bool HostProcess::startDetached(const Options& options) {
	QProcess process;
	configure(&process, options);
	process.setStandardInputFile(QProcess::nullDevice());
	process.setStandardOutputFile(QProcess::nullDevice());
	process.setStandardErrorFile(QProcess::nullDevice());
	return process.startDetached();
}

void HostProcess::write(const QByteArray& data) {
	if (!this->process || !this->stdinWanted) return;
	if (this->process->state() == QProcess::NotRunning) return;

	// What the program does not read is kept here, in the shell.
	if (this->process->bytesToWrite() + data.size() > MAX_BACKLOG) {
		qCWarning(logHostProcess) << "A worker wrote more than" << this->process->program()
		                          << "reads, which is stopped.";
		this->process->kill();
		return;
	}

	this->process->write(data);
}

void HostProcess::closeInput() {
	if (this->process) this->process->closeWriteChannel();
}

void HostProcess::signal(qint32 signal) {
	if (!this->process || this->process->state() == QProcess::NotRunning) return;
	if (signal < 1 || signal > 31) return;
	const auto pid = this->process->processId();
	if (pid > 0) kill(static_cast<pid_t>(pid), signal); // NOLINT
}

void HostProcess::onStarted() {
	if (!this->channel) return;

	this->channel->send({
	    {"t", "proc.started"},
	    {"id", this->id},
	    {"pid", this->process->processId()},
	});

	for (const auto& output: this->outputs) {
		if (output.fd != -1) output.notifier->setEnabled(true);
	}
}

// Reads once each time, so a program that never stops writing leaves the event loop its turn.
void HostProcess::read(Output& output) {
	if (output.fd == -1) return;

	// The rest waits in the pipe, and the program with it.
	if (this->channel && this->channel->queued() > MAX_QUEUED) {
		this->waitForDrain();
		return;
	}

	std::array<char, CHUNK> data {};
	const auto count = ::read(output.fd, data.data(), data.size());
	if (count == -1 && errno == EINTR) return;
	if (count == -1 && errno == EAGAIN && !this->exited) return;

	if (count <= 0 || !this->channel) {
		HostProcess::closeOutput(output);
		return;
	}

	this->channel->send({
	    {"t", "proc.out"},
	    {"id", this->id},
	    {"stream", output.number},
	    {"data", QString::fromLatin1(QByteArray(data.data(), count).toBase64())},
	});

	if (!this->exited) return;
	this->unread -= count;
	if (this->unread <= 0) HostProcess::closeOutput(output);
}

void HostProcess::waitForDrain() {
	if (this->waitingForDrain) return;
	this->waitingForDrain = true;

	for (const auto& output: this->outputs) {
		if (output.fd != -1) output.notifier->setEnabled(false);
	}

	QObject::connect(
	    this->channel,
	    &Channel::drained,
	    this,
	    &HostProcess::onDrained,
	    Qt::SingleShotConnection
	);
}

void HostProcess::onDrained() {
	this->waitingForDrain = false;

	if (this->exited) {
		this->readRest();
		return;
	}

	for (const auto& output: this->outputs) {
		if (output.fd != -1) output.notifier->setEnabled(true);
	}
}

// The worker is told that the process ended once it has all of its output.
void HostProcess::readRest() {
	for (auto& output: this->outputs) {
		while (output.fd != -1 && !this->waitingForDrain) this->read(output);
	}

	if (!this->waitingForDrain) this->end(QString());
}

void HostProcess::onTimeout() {
	if (!this->process || this->process->state() == QProcess::NotRunning) return;
	this->timedOut = true;
	this->process->kill();
}

void HostProcess::onFinished(qint32 exitCode, QProcess::ExitStatus status) {
	this->exited = true;
	this->unread = MAX_REST;
	this->exitCode = exitCode;
	this->crashed = status == QProcess::CrashExit;
	this->timeout.stop();

	for (const auto& output: this->outputs) {
		if (output.fd != -1) output.notifier->setEnabled(false);
	}

	if (!this->waitingForDrain) this->readRest();
}

void HostProcess::onErrorOccurred(QProcess::ProcessError error) {
	if (error != QProcess::FailedToStart) return;
	this->end(QStringLiteral("the program could not be started"));
}

void HostProcess::end(const QString& error) {
	if (this->ended) return;
	this->ended = true;
	this->timeout.stop();
	emit this->finished(this->id, this->exitCode, this->crashed, this->timedOut, error);
}

} // namespace qs::sandbox
