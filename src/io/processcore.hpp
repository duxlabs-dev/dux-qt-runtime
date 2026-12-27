#pragma once

#include <utility>

#include <qbytearray.h>
#include <qcontainerfwd.h>
#include <qlist.h>
#include <qmap.h>
#include <qprocess.h>
#include <qqmlintegration.h>
#include <qtclasshelpermacros.h>
#include <qtypes.h>
#include <qvariant.h>

namespace qs::io::process {

class ProcessContext {
	Q_PROPERTY(QList<QString> command MEMBER command WRITE setCommand);
	Q_PROPERTY(QVariantMap environment MEMBER environment WRITE setEnvironment);
	Q_PROPERTY(bool clearEnvironment MEMBER clearEnvironment WRITE setClearEnvironment);
	Q_PROPERTY(QString workingDirectory MEMBER workingDirectory WRITE setWorkingDirectory);
	Q_PROPERTY(bool unbindStdout MEMBER unbindStdout WRITE setUnbindStdout);
	Q_PROPERTY(bool xdgActivation MEMBER xdgActivation);
	Q_GADGET;
	QML_STRUCTURED_VALUE;
	QML_VALUE_TYPE(processContext);

public:
	ProcessContext() = default;
	// Making this a Q_INVOKABLE does not work with QML_STRUCTURED_VALUe in Qt 6.9.
	explicit ProcessContext(QList<QString> command): command(std::move(command)), commandSet(true) {}

	void setCommand(QList<QString> command) {
		this->command = std::move(command);
		this->commandSet = true;
	}

	void setEnvironment(QVariantMap environment) {
		this->environment = std::move(environment);
		this->environmentSet = true;
	}

	void setClearEnvironment(bool clearEnvironment) {
		this->clearEnvironment = clearEnvironment;
		this->clearEnvironmentSet = true;
	}

	void setWorkingDirectory(QString workingDirectory) {
		this->workingDirectory = std::move(workingDirectory);
		this->workingDirectorySet = true;
	}

	void setUnbindStdout(bool unbindStdout) { this->unbindStdout = unbindStdout; }

	QList<QString> command;
	QVariantMap environment;
	bool clearEnvironment = false;
	QString workingDirectory;

	bool commandSet : 1 = false;
	bool environmentSet : 1 = false;
	bool clearEnvironmentSet : 1 = false;
	bool workingDirectorySet : 1 = false;
	bool unbindStdout : 1 = true;
	bool xdgActivation = false;
};

void setupProcessEnvironment(
    QProcess* process,
    bool clear,
    const QVariantMap& envChanges,
    const QObject* owner = nullptr
);

// Starts processes somewhere other than under this one. A sandboxed worker has one, which
// hands every process to the shell: started by the worker itself, a process would be confined
// with it. Null in any other program.
class ProcessRelay {
public:
	class Listener {
	public:
		Listener() = default;
		virtual ~Listener() = default;
		Q_DISABLE_COPY_MOVE(Listener);

		virtual void relayStarted(qint64 processId) = 0;
		virtual void relayOutput(bool isStderr, const QByteArray& data) = 0;
		// With an error the process was refused or could not start.
		virtual void relayFinished(qint32 exitCode, bool crashed, const QString& error) = 0;
		// If the process keeps up with its input. More than it reads for long ends it.
		virtual void relayInputWanted(bool /*wanted*/) {}
		// The object of the QML code that starts it.
		[[nodiscard]] virtual const QObject* relayOwner() const = 0;
	};

	struct Streams {
		bool stdoutWanted = false;
		bool stderrWanted = false;
		bool stdinWanted = false;
	};

	ProcessRelay() = default;
	virtual ~ProcessRelay() = default;
	Q_DISABLE_COPY_MOVE(ProcessRelay);

	// The handle the other calls take. The listener hears nothing more after forget().
	virtual qint64 start(Listener* listener, const ProcessContext& context, Streams streams) = 0;
	virtual void write(qint64 handle, const QByteArray& data) = 0;
	virtual void closeInput(qint64 handle) = 0;
	// Leaves the output with the process, which then waits to write more.
	virtual void pause(qint64 handle, bool paused) = 0;
	virtual void signal(qint64 handle, qint32 signal) = 0;
	// A process that was started here after all was sent a SIGSTOP. It may be one that asked the
	// relay for another, and cannot pass this signal on by itself.
	virtual void stoppedHere(qint32 /*processId*/) {}
	virtual void forget(qint64 handle) = 0;
	virtual void startDetached(const ProcessContext& context) = 0;
	// False for a command that is started here after all.
	[[nodiscard]] virtual bool relays(const QList<QString>& /*command*/) const { return true; }
	// Whose code starts a process, by its files. One that is started here is told in its
	// environment, for what it may later ask of the relay itself.
	[[nodiscard]] virtual QString callers(const QObject* /*owner*/) const { return QString(); }

	static ProcessRelay* instance() { return ProcessRelay::current; }
	// The relay that starts this command, null if it starts here.
	static ProcessRelay* forCommand(const QList<QString>& command) {
		auto* relay = ProcessRelay::current;
		return relay && relay->relays(command) ? relay : nullptr;
	}
	static void set(ProcessRelay* relay) { ProcessRelay::current = relay; }

private:
	static ProcessRelay* current; // NOLINT
};

} // namespace qs::io::process
