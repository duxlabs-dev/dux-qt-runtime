#include "process.hpp"
#include <csignal> // NOLINT
#include <utility>

#include <qcontainerfwd.h>
#include <qdir.h>
#include <qlist.h>
#include <qlogging.h>
#include <qmap.h>
#include <qobject.h>
#include <qprocess.h>
#include <qqmlinfo.h>
#include <qtmetamacros.h>
#include <qtypes.h>
#include <qvariant.h>

#include "../core/common.hpp"
#include "../core/generation.hpp"
#include "../core/qmlglobal.hpp"
#include "../core/reload.hpp"
#include "datastream.hpp"
#include "processcore.hpp"

using qs::io::process::ProcessContext;
using qs::io::process::ProcessRelay;

Process::Process(QObject* parent): PostReloadHook(parent) {
	QObject::connect(
	    QuickshellSettings::instance(),
	    &QuickshellSettings::workingDirectoryChanged,
	    this,
	    &Process::onGlobalWorkingDirectoryChanged
	);
}

Process::~Process() {
	if (this->relayHandle != 0) {
		if (auto* relay = ProcessRelay::instance()) relay->forget(this->relayHandle);
	}

	if (this->process != nullptr && this->process->processId() != 0) {
		// Deleting after the process finishes hides the process destroyed warning in logs
		QObject::connect(this->process, &QProcess::finished, [p = this->process] { delete p; });

		this->process->setParent(nullptr);
		this->process->kill();
	}
}

void Process::onPostReload() { this->startProcessIfReady(); }

bool Process::isRunning() const { return this->process != nullptr || this->relayHandle != 0; }

void Process::setRunning(bool running) {
	this->targetRunning = running;
	if (running) {
		this->startProcessIfReady();
		return;
	}

	if (!this->isRunning()) return;

	if (this->relayHandle != 0) {
		if (auto* relay = ProcessRelay::instance()) relay->signal(this->relayHandle, SIGTERM);
		return;
	}

#ifdef Q_OS_WIN
	// QProcess::terminate() asks the program's windows to close, which a console program has none of.
	this->process->kill();
#else
	this->process->terminate();
#endif
}

QVariant Process::processId() const {
	if (this->relayProcessId != 0) return QVariant::fromValue(this->relayProcessId);
	if (this->process == nullptr) return QVariant::fromValue(nullptr);
	return QVariant::fromValue(this->process->processId());
}

QList<QString> Process::command() const { return this->mCommand; }

void Process::setCommand(QList<QString> command) {
	if (this->mCommand == command) return;
	this->mCommand = std::move(command);

	emit this->commandChanged();
	this->startProcessIfReady();
}

QString Process::workingDirectory() const {
	if (this->mWorkingDirectory.isEmpty()) return QDir::current().absolutePath();
	else return this->mWorkingDirectory;
}

void Process::setWorkingDirectory(const QString& workingDirectory) {
	auto absolute =
	    workingDirectory.isEmpty() ? workingDirectory : QDir(workingDirectory).absolutePath();
	if (absolute == this->mWorkingDirectory) return;
	this->mWorkingDirectory = absolute;
	emit this->workingDirectoryChanged();
}

void Process::onGlobalWorkingDirectoryChanged() {
	if (this->mWorkingDirectory.isEmpty()) {
		emit this->workingDirectoryChanged();
	}
}

QVariantMap Process::environment() const { return this->mEnvironment; }

void Process::setEnvironment(QVariantMap environment) {
	if (environment == this->mEnvironment) return;
	this->mEnvironment = std::move(environment);
	emit this->environmentChanged();
}

bool Process::environmentCleared() const { return this->mClearEnvironment; }

void Process::setEnvironmentCleared(bool cleared) {
	if (cleared == this->mClearEnvironment) return;
	this->mClearEnvironment = cleared;
	emit this->environmentClearChanged();
}

DataStreamParser* Process::stdoutParser() const { return this->mStdoutParser; }

void Process::setStdoutParser(DataStreamParser* parser) {
	if (parser == this->mStdoutParser) return;

	if (this->mStdoutParser != nullptr) {
		QObject::disconnect(this->mStdoutParser, nullptr, this, nullptr);

		if (this->process != nullptr) {
			this->process->closeReadChannel(QProcess::StandardOutput);
			this->process->readAllStandardOutput(); // discard
			this->stdoutBuffer.clear();
		}
	}

	this->mStdoutParser = parser;

	if (parser != nullptr) {
		QObject::connect(parser, &QObject::destroyed, this, &Process::onStdoutParserDestroyed);
	}

	emit this->stdoutParserChanged();

	if (parser != nullptr && !this->stdoutBuffer.isEmpty()) {
		parser->parseBytes(this->stdoutBuffer, this->stdoutBuffer);
	}
}

void Process::onStdoutParserDestroyed() {
	this->mStdoutParser = nullptr;
	emit this->stdoutParserChanged();
}

DataStreamParser* Process::stderrParser() const { return this->mStderrParser; }

void Process::setStderrParser(DataStreamParser* parser) {
	if (parser == this->mStderrParser) return;

	if (this->mStderrParser != nullptr) {
		QObject::disconnect(this->mStderrParser, nullptr, this, nullptr);

		if (this->process != nullptr) {
			this->process->closeReadChannel(QProcess::StandardError);
			this->process->readAllStandardError(); // discard
			this->stderrBuffer.clear();
		}
	}

	this->mStderrParser = parser;

	if (parser != nullptr) {
		QObject::connect(parser, &QObject::destroyed, this, &Process::onStderrParserDestroyed);
	}

	emit this->stderrParserChanged();

	if (parser != nullptr && !this->stderrBuffer.isEmpty()) {
		parser->parseBytes(this->stderrBuffer, this->stderrBuffer);
	}
}

void Process::onStderrParserDestroyed() {
	this->mStderrParser = nullptr;
	emit this->stderrParserChanged();
}

bool Process::stdinEnabled() const { return this->mStdinEnabled; }

void Process::setStdinEnabled(bool enabled) {
	if (enabled == this->mStdinEnabled) return;
	this->mStdinEnabled = enabled;

	if (!enabled && this->process != nullptr) {
		this->process->closeWriteChannel();
	}

	if (!enabled && this->relayHandle != 0) {
		if (auto* relay = ProcessRelay::instance()) relay->closeInput(this->relayHandle);
	}

	emit this->stdinEnabledChanged();
}

void Process::startProcessIfReady() {
	if (this->isRunning() || !this->isPostReload || !this->targetRunning || this->mCommand.isEmpty())
		return;

	this->targetRunning = false;

	auto& cmd = this->mCommand.first();
	if (cmd.startsWith("file://")) {
		cmd = qs::Common::localPath(cmd);
	} else if (cmd.startsWith("root://")) {
		cmd = cmd.sliced(7);
		auto& root = EngineGeneration::findObjectGeneration(this)->rootPath;
		cmd = root.filePath(cmd.startsWith('/') ? cmd.sliced(1) : cmd);
	}

	if (auto* relay = ProcessRelay::forCommand(this->mCommand)) {
		this->stdoutBuffer.clear();
		this->stderrBuffer.clear();

		this->relayHandle = relay->start(
		    this,
		    this->context(),
		    {
		        .stdoutWanted = this->mStdoutParser != nullptr,
		        .stderrWanted = this->mStderrParser != nullptr,
		        .stdinWanted = this->mStdinEnabled,
		    }
		);

		return;
	}

	auto args = this->mCommand.sliced(1);

	this->process = new QProcess(this);

	// clang-format off
	QObject::connect(this->process, &QProcess::started, this, &Process::onStarted);
	QObject::connect(this->process, &QProcess::finished, this, &Process::onFinished);
	QObject::connect(this->process, &QProcess::errorOccurred, this, &Process::onErrorOccurred);
	QObject::connect(this->process, &QProcess::readyReadStandardOutput, this, &Process::onStdoutReadyRead);
	QObject::connect(this->process, &QProcess::readyReadStandardError, this, &Process::onStderrReadyRead);
	// clang-format on

	this->stdoutBuffer.clear();
	this->stderrBuffer.clear();

	if (this->mStdoutParser == nullptr) this->process->closeReadChannel(QProcess::StandardOutput);
	if (this->mStderrParser == nullptr) this->process->closeReadChannel(QProcess::StandardError);
	if (!this->mStdinEnabled) this->process->closeWriteChannel();

	this->setupEnvironment(this->process);
	this->process->start(cmd, args);
}

void Process::exec(QList<QString> command) {
	this->exec(qs::io::process::ProcessContext(std::move(command)));
}

void Process::exec(const qs::io::process::ProcessContext& context) {
	this->setRunning(false);
	if (context.commandSet) this->setCommand(context.command);
	if (context.environmentSet) this->setEnvironment(context.environment);
	if (context.clearEnvironmentSet) this->setEnvironmentCleared(context.clearEnvironment);
	if (context.workingDirectorySet) this->setWorkingDirectory(context.workingDirectory);

	if (this->mCommand.isEmpty()) {
		qmlWarning(this) << "Cannot start process as command is empty.";
		return;
	}

	this->setRunning(true);
}

void Process::startDetached() {
	if (this->mCommand.isEmpty()) {
		qmlWarning(this) << "Cannot start process as command is empty.";
		return;
	}

	if (auto* relay = ProcessRelay::forCommand(this->mCommand)) {
		relay->startDetached(this->context());
		return;
	}

	auto& cmd = this->mCommand.first();
	auto args = this->mCommand.sliced(1);

	QProcess process;

	this->setupEnvironment(&process);
	process.setProgram(cmd);
	process.setArguments(args);

	process.setStandardInputFile(QProcess::nullDevice());
	process.setStandardOutputFile(QProcess::nullDevice());
	process.setStandardErrorFile(QProcess::nullDevice());

	process.startDetached();
}

void Process::setupEnvironment(QProcess* process) {
	if (!this->mWorkingDirectory.isEmpty()) {
		process->setWorkingDirectory(this->mWorkingDirectory);
	}

	qs::io::process::setupProcessEnvironment(
	    process,
	    this->mClearEnvironment,
	    this->mEnvironment,
	    this
	);
}

ProcessContext Process::context() const {
	auto context = ProcessContext(this->mCommand);
	context.setEnvironment(this->mEnvironment);
	context.setClearEnvironment(this->mClearEnvironment);
	context.setWorkingDirectory(this->mWorkingDirectory);
	return context;
}

void Process::relayStarted(qint64 processId) {
	this->relayProcessId = processId;
	this->onStarted();
}

void Process::relayOutput(bool isStderr, const QByteArray& data) {
	auto* parser = isStderr ? this->mStderrParser : this->mStdoutParser;
	if (!parser) return;

	auto incoming = data;
	parser->parseBytes(incoming, isStderr ? this->stderrBuffer : this->stdoutBuffer);
}

void Process::relayFinished(qint32 exitCode, bool crashed, const QString& error) {
	this->relayHandle = 0;
	this->relayProcessId = 0;

	if (!error.isEmpty()) {
		// QDebug's operator<< for a list takes the stream by value.
		// NOLINTNEXTLINE(cppcoreguidelines-slicing)
		qmlWarning(this) << "Process was not started: " << error << " Command: " << this->mCommand;
		emit this->runningChanged();
		this->startProcessIfReady();
		return;
	}

	this->processEnded(exitCode, crashed ? QProcess::CrashExit : QProcess::NormalExit);
}

void Process::onStarted() {
	emit this->processIdChanged();
	emit this->runningChanged();
	emit this->started();
}

void Process::onFinished(qint32 exitCode, QProcess::ExitStatus exitStatus) {
	QObject::disconnect(this->process, nullptr, this, nullptr);
	this->process->deleteLater();
	this->process = nullptr;
	this->processEnded(exitCode, exitStatus);
}

void Process::processEnded(qint32 exitCode, QProcess::ExitStatus exitStatus) {
	if (this->mStdoutParser) this->mStdoutParser->streamEnded(this->stdoutBuffer);
	if (this->mStderrParser) this->mStderrParser->streamEnded(this->stderrBuffer);
	this->stdoutBuffer.clear();
	this->stderrBuffer.clear();

	emit this->exited(exitCode, exitStatus);
	emit this->runningChanged();
	emit this->processIdChanged();

	this->startProcessIfReady(); // for `running = false; running = true`
}

void Process::onErrorOccurred(QProcess::ProcessError error) {
	if (error == QProcess::FailedToStart) { // other cases should be covered by other events
		qWarning() << "Process failed to start, likely because the binary could not be found. Command:"
		           << this->mCommand;
		QObject::disconnect(this->process, nullptr, this, nullptr);
		this->process->deleteLater();
		this->process = nullptr;
		emit this->runningChanged();
	}
}

void Process::onStdoutReadyRead() {
	if (this->mStdoutParser == nullptr) return;
	auto buf = this->process->readAllStandardOutput();
	this->mStdoutParser->parseBytes(buf, this->stdoutBuffer);
}

void Process::onStderrReadyRead() {
	if (this->mStderrParser == nullptr) return;
	auto buf = this->process->readAllStandardError();
	this->mStderrParser->parseBytes(buf, this->stderrBuffer);
}

void Process::signal(qint32 signal) {
	if (this->relayHandle != 0) {
		if (auto* relay = ProcessRelay::instance()) relay->signal(this->relayHandle, signal);
		return;
	}

	if (this->process == nullptr) return;

#ifdef Q_OS_WIN
	constexpr qint32 sigkill = 9;
	constexpr qint32 sigterm = 15;

	if (signal != sigkill && signal != sigterm) {
		qmlWarning(this) << "Cannot send signal" << signal << "as windows has no signals.";
		return;
	}

	this->process->kill();
#else
	const auto pid = static_cast<qint32>(this->process->processId());
	kill(pid, signal); // NOLINT
	// NOLINTNEXTLINE(misc-include-cleaner)
	if (auto* relay = ProcessRelay::instance(); relay && signal == SIGSTOP) relay->stoppedHere(pid);
#endif
}

void Process::write(const QString& data) {
	if (this->relayHandle != 0) {
		if (auto* relay = ProcessRelay::instance()) relay->write(this->relayHandle, data.toUtf8());
		return;
	}

	if (this->process == nullptr) return;
	this->process->write(data.toUtf8());
}
