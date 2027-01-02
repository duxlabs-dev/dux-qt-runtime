#include "hostprocess.hpp"
#include <array>
#include <cerrno>
#include <csignal> // NOLINT
#include <cstddef>

#include <fcntl.h>
#include <qbytearray.h>
#include <qcoreapplication.h>
#include <qjsonobject.h>
#include <qlist.h>
#include <qlogging.h>
#include <qloggingcategory.h>
#include <qminmax.h>
#include <qnamespace.h>
#include <qobject.h>
#include <qprocess.h>
#include <qscopeguard.h>
#include <qsocketnotifier.h>
#include <qstring.h>
#include <qtimer.h>
#include <qtmetamacros.h>
#include <qtypes.h>
#include <sys/prctl.h>
#include <sys/syscall.h>
#include <unistd.h>

#include "../core/logcat.hpp"
#include "../io/processcore.hpp"
#include "channel.hpp"
#include "workerfiles.hpp" // NOLINT(misc-include-cleaner)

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
// The worker is told to wait with more from here on.
constexpr qint64 HOLD_BACKLOG = 1024LL * 1024;
// Milliseconds for a program that is asked to end, as a recorder that has to finish its file.
constexpr int STOP_GRACE = 5000;

void askToEnd(QProcess* process) {
	const auto pid = process->processId();
	process->terminate();
	// One that is stopped gets nothing before this.
	if (pid > 0) kill(static_cast<pid_t>(pid), SIGCONT); // NOLINT(misc-include-cleaner)
	QTimer::singleShot(STOP_GRACE, process, &QProcess::kill);
}

// With `tied` it is asked to end should the shell be gone without having done so.
void configure(QProcess* process, const HostProcess::Options& options, bool tied) {
	qs::io::process::setupProcessEnvironment(process, options.clearEnvironment, options.environment);

	const auto& cwd = options.workingDirectory;
	process->setWorkingDirectory(cwd.isEmpty() ? QStringLiteral("/") : cwd);
	process->setProgram(options.command.first());
	process->setArguments(options.command.sliced(1));

	const auto fds = options.files ? options.files->descriptors() : QList<int>();

	process->setChildProcessModifier([fds, tied] {
		for (const auto fd: fds) fcntl(fd, F_SETFD, 0); // NOLINT
		if (tied) prctl(PR_SET_PDEATHSIG, SIGTERM);     // NOLINT
	});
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
	auto* process = this->process;

	if (!process || process->state() == QProcess::NotRunning) {
		for (auto& output: this->outputs) HostProcess::closeOutput(output);
		return;
	}

	QObject::disconnect(process, nullptr, this, nullptr);
	// Killed with the application, if it has not ended by then.
	process->setParent(QCoreApplication::instance());

	// Its files and the pipes it writes to stay until it has ended: with those closed, a line of
	// its log would be the end of it.
	for (auto& output: this->outputs) {
		if (output.fd != -1) output.notifier->setEnabled(false);
	}

	QObject::connect(
	    process,
	    &QProcess::finished,
	    process,
	    [process,
	     files = this->files,
	     first = this->outputs.at(0).fd,
	     second = this->outputs.at(1).fd] {
		    if (first != -1) ::close(first);
		    if (second != -1) ::close(second);
		    process->deleteLater();
	    }
	);

	if (!process->parent()) process->kill();
	else if (!this->stopping) askToEnd(process);
}

void HostProcess::stop() {
	if (this->stopping || !this->process || this->process->state() == QProcess::NotRunning) return;
	this->stopping = true;
	// What it still writes is read and dropped.
	this->pause(false);
	askToEnd(this->process);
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
	configure(this->process, options, true);

	// clang-format off
	QObject::connect(this->process, &QProcess::started, this, &HostProcess::onStarted);
	QObject::connect(this->process, &QProcess::finished, this, &HostProcess::onFinished);
	QObject::connect(this->process, &QProcess::errorOccurred, this, &HostProcess::onErrorOccurred);
	QObject::connect(this->process, &QProcess::bytesWritten, this, &HostProcess::onInputTaken);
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
	this->files = options.files;
	this->process->start();
	if (options.files) options.files->closeDescriptors();
}

bool HostProcess::startDetached(const Options& options) {
	QProcess process;
	configure(&process, options, false);
	process.setStandardInputFile(QProcess::nullDevice());
	process.setStandardOutputFile(QProcess::nullDevice());
	process.setStandardErrorFile(QProcess::nullDevice());
	qint64 pid = 0;
	if (!process.startDetached(&pid)) return false;
	if (!options.files) return true;
	options.files->closeDescriptors();
	options.files->keep();

	// Without this to tell when it is over, its files stay where it looks for them.
	const auto fd = static_cast<int>(syscall(SYS_pidfd_open, static_cast<pid_t>(pid), 0)); // NOLINT
	if (fd == -1) return true;
	auto* notifier = new QSocketNotifier(fd, QSocketNotifier::Read, QCoreApplication::instance());

	QObject::connect(
	    notifier,
	    &QSocketNotifier::activated,
	    notifier,
	    [notifier, fd, files = options.files] {
		    files->remove();
		    notifier->setEnabled(false);
		    ::close(fd);
		    notifier->deleteLater();
	    }
	);

	return true;
}

qint64 HostProcess::backlog() const { return this->process ? this->process->bytesToWrite() : 0; }

void HostProcess::write(const QByteArray& data, qint64 room) {
	if (!this->process || !this->stdinWanted) return;
	if (this->process->state() == QProcess::NotRunning) return;

	// What the program does not read is kept here, in the shell.
	if (this->backlog() + data.size() > qMin(MAX_BACKLOG, room)) {
		qCWarning(logHostProcess) << "A worker wrote more than" << this->process->program()
		                          << "reads, which is stopped.";
		this->process->kill();
		return;
	}

	this->process->write(data);

	if (this->inputHeld || this->process->bytesToWrite() < HOLD_BACKLOG || !this->channel) return;
	this->inputHeld = true;
	this->channel->send({{"t", "proc.input"}, {"id", this->id}, {"wanted", false}});
}

void HostProcess::onInputTaken() {
	if (!this->inputHeld || !this->stdinWanted || !this->channel) return;
	if (this->process->bytesToWrite() > HOLD_BACKLOG / 2) return;
	this->inputHeld = false;
	this->channel->send({{"t", "proc.input"}, {"id", this->id}, {"wanted", true}});
}

// Unlike a pause, this is for good, and the worker keeps nothing more for it.
void HostProcess::sendInputOver() {
	if (this->channel) this->channel->send({{"t", "proc.input"}, {"id", this->id}, {"over", true}});
}

void HostProcess::closeInput() {
	if (this->process) this->process->closeWriteChannel();
}

void HostProcess::pause(bool paused) {
	this->paused = paused;
	if (this->exited || this->waitingForDrain) return;

	for (const auto& output: this->outputs) {
		if (output.fd != -1) output.notifier->setEnabled(!paused);
	}
}

void HostProcess::signal(qint32 signal) {
	if (!this->process || this->process->state() == QProcess::NotRunning) return;
	// The two between are the C library's own.
	// NOLINTNEXTLINE(misc-include-cleaner)
	if (signal < 1 || signal > SIGRTMAX || (signal > 31 && signal < SIGRTMIN)) return;
	const auto pid = this->process->processId();
	if (pid > 0) kill(static_cast<pid_t>(pid), signal); // NOLINT
}

void HostProcess::onStarted() {
	if (!this->channel) return;

	// First, so that a script's input is not read for a program that gets none.
	if (!this->stdinWanted) this->sendInputOver();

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
	if (!this->stopping && this->channel && this->channel->queued() > MAX_QUEUED) {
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

	if (!this->stopping) {
		this->channel->send({
		    {"t", "proc.out"},
		    {"id", this->id},
		    {"stream", output.number},
		    {"data", QString::fromLatin1(QByteArray(data.data(), count).toBase64())},
		});
	}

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
		if (output.fd != -1) output.notifier->setEnabled(!this->paused);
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
	// It closed its input and runs on.
	if (error == QProcess::WriteError && this->stdinWanted) {
		this->stdinWanted = false;
		this->sendInputOver();
		return;
	}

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
