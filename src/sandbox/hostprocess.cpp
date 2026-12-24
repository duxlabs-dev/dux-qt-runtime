#include "hostprocess.hpp"
#include <csignal> // NOLINT

#include <qbytearray.h>
#include <qjsonobject.h>
#include <qlogging.h>
#include <qloggingcategory.h>
#include <qnamespace.h>
#include <qobject.h>
#include <qprocess.h>
#include <qstring.h>
#include <qtmetamacros.h>
#include <qtypes.h>

#include "../core/logcat.hpp"
#include "../io/processcore.hpp"
#include "channel.hpp"

namespace qs::sandbox {

namespace {
QS_LOGGING_CATEGORY(logHostProcess, "quickshell.sandbox.process", QtWarningMsg);

// One message of output, before encoding.
constexpr qint64 CHUNK = 48LL * 1024;
// Output waits in the process's pipe while the worker has this much to take.
constexpr qsizetype MAX_QUEUED = static_cast<qsizetype>(1024) * 1024;
// A worker that leaves this much unread has stopped reading.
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
	if (!this->process || this->process->state() == QProcess::NotRunning) return;

	// Deleted once it has ended, without waiting for that here.
	QObject::disconnect(this->process, nullptr, this, nullptr);
	QObject::connect(this->process, &QProcess::finished, this->process, &QObject::deleteLater);
	this->process->setParent(nullptr);
	this->process->kill();
}

void HostProcess::start(const Options& options) {
	this->stdoutWanted = options.stdoutWanted;
	this->stderrWanted = options.stderrWanted;

	this->process = new QProcess(this);
	configure(this->process, options);

	// clang-format off
	QObject::connect(this->process, &QProcess::started, this, &HostProcess::onStarted);
	QObject::connect(this->process, &QProcess::finished, this, &HostProcess::onFinished);
	QObject::connect(this->process, &QProcess::errorOccurred, this, &HostProcess::onErrorOccurred);
	QObject::connect(this->process, &QProcess::readyReadStandardOutput, this, &HostProcess::pump);
	QObject::connect(this->process, &QProcess::readyReadStandardError, this, &HostProcess::pump);
	// clang-format on

	if (!this->stdoutWanted) this->process->setStandardOutputFile(QProcess::nullDevice());
	if (!this->stderrWanted) this->process->setStandardErrorFile(QProcess::nullDevice());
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
	if (!this->process || this->process->state() != QProcess::Running) return;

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
	if (!this->process || this->process->state() != QProcess::Running) return;
	if (signal < 1 || signal > 31) return;
	kill(static_cast<pid_t>(this->process->processId()), signal); // NOLINT
}

void HostProcess::onStarted() {
	if (!this->channel) return;

	this->channel->send({
	    {"t", "proc.started"},
	    {"id", this->id},
	    {"pid", this->process->processId()},
	});
}

bool HostProcess::pumpStream(QProcess::ProcessChannel stream) {
	this->process->setReadChannel(stream);

	while (this->process->bytesAvailable() > 0) {
		if (this->channel->queued() > MAX_QUEUED) return false;

		this->channel->send({
		    {"t", "proc.out"},
		    {"id", this->id},
		    {"stream", stream == QProcess::StandardError ? 2 : 1},
		    {"data", QString::fromLatin1(this->process->read(CHUNK).toBase64())},
		});

		if (!this->channel) return true;
	}

	return true;
}

void HostProcess::pump() {
	if (!this->process || !this->channel) return;

	auto done = true;
	if (this->stdoutWanted) done = this->pumpStream(QProcess::StandardOutput) && done;
	if (done && this->channel && this->stderrWanted) done = this->pumpStream(QProcess::StandardError);
	if (done || !this->channel) return;

	this->process->setReadChannel(QProcess::StandardOutput);
	auto backlog = this->process->bytesAvailable();
	this->process->setReadChannel(QProcess::StandardError);
	backlog += this->process->bytesAvailable();

	if (backlog > MAX_BACKLOG) {
		qCWarning(logHostProcess) << "A worker stopped reading the output of"
		                          << this->process->program() << "which is stopped.";
		this->process->kill();
		return;
	}

	if (this->waitingForDrain) return;
	this->waitingForDrain = true;

	QObject::connect(
	    this->channel,
	    &Channel::drained,
	    this,
	    [this] {
		    this->waitingForDrain = false;
		    this->pump();
	    },
	    Qt::SingleShotConnection
	);
}

void HostProcess::onTimeout() {
	if (!this->process || this->process->state() == QProcess::NotRunning) return;
	this->timedOut = true;
	this->process->kill();
}

void HostProcess::onFinished(qint32 exitCode, QProcess::ExitStatus status) {
	// What is left goes out whole: the worker is told the process ended right after.
	if (this->channel) {
		for (const auto stream: {QProcess::StandardOutput, QProcess::StandardError}) {
			const auto wanted =
			    stream == QProcess::StandardOutput ? this->stdoutWanted : this->stderrWanted;
			if (!wanted) continue;
			this->process->setReadChannel(stream);

			while (this->channel && this->process->bytesAvailable() > 0) {
				this->channel->send({
				    {"t", "proc.out"},
				    {"id", this->id},
				    {"stream", stream == QProcess::StandardError ? 2 : 1},
				    {"data", QString::fromLatin1(this->process->read(CHUNK).toBase64())},
				});
			}
		}
	}

	this->end(exitCode, status == QProcess::CrashExit, QString());
}

void HostProcess::onErrorOccurred(QProcess::ProcessError error) {
	if (error != QProcess::FailedToStart) return;
	this->end(-1, false, QStringLiteral("the program could not be started"));
}

void HostProcess::end(qint32 exitCode, bool crashed, const QString& error) {
	if (this->ended) return;
	this->ended = true;
	this->timeout.stop();
	emit this->finished(this->id, exitCode, crashed, this->timedOut, error);
}

} // namespace qs::sandbox
