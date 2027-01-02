#pragma once

#include <array>
#include <memory>

#include <qbytearray.h>
#include <qlist.h>
#include <qmap.h>
#include <qobject.h>
#include <qpointer.h>
#include <qprocess.h>
#include <qsocketnotifier.h>
#include <qstring.h>
#include <qtclasshelpermacros.h>
#include <qtimer.h>
#include <qtmetamacros.h>
#include <qtypes.h>
#include <qvariant.h>

namespace qs::sandbox {

class Channel;
class WorkerFiles;

// A process the shell runs on a worker's behalf. Its output goes to the worker as it comes,
// no faster than the worker takes it, and the worker's writes and signals reach it.
class HostProcess: public QObject {
	Q_OBJECT;

public:
	struct Options {
		QList<QString> command;
		QVariantMap environment;
		bool clearEnvironment = false;
		// The root when empty: the shell's own would be a place to leave files in.
		QString workingDirectory;
		// Milliseconds the process gets, 0 for as long as the worker runs.
		int timeout = 0;
		bool stdoutWanted = false;
		bool stderrWanted = false;
		bool stdinWanted = false;
		// Files of the worker's that are in the command, if any.
		std::shared_ptr<WorkerFiles> files;
	};

	explicit HostProcess(qint64 id, Channel* channel, QObject* parent);
	~HostProcess() override;
	Q_DISABLE_COPY_MOVE(HostProcess);

	void start(const Options& options);
	// Stops the process if it has more than `room` to read by now, or more than any may have.
	void write(const QByteArray& data, qint64 room);
	// Bytes of input it has yet to read.
	[[nodiscard]] qint64 backlog() const;
	void closeInput();
	// Stops reading what the process writes while it runs.
	void pause(bool paused);
	void signal(qint32 signal);
	// Asks it to end, with a few seconds to finish what it is at. It is killed after that. The
	// same goes for one that still runs when this is deleted.
	void stop();

	// Runs it with no ties to the shell or the worker. False if it could not start.
	static bool startDetached(const Options& options);

signals:
	// The process is over, or never started when error is set. Emitted once.
	void finished(qint64 id, qint32 exitCode, bool crashed, bool timedOut, const QString& error);

private slots:
	void onStarted();
	void onFinished(qint32 exitCode, QProcess::ExitStatus status);
	void onErrorOccurred(QProcess::ProcessError error);
	void onTimeout();
	void onDrained();
	void onInputTaken();

private:
	void sendInputOver();
	// A pipe the process writes its output to. QProcess would read all there is into the
	// shell's memory, however little of it the worker takes.
	struct Output {
		int number = 0;
		int fd = -1;
		QSocketNotifier* notifier = nullptr;
	};

	// The file for the process to write to, empty if there is none to be had.
	QString openOutput(Output& output, int& writeEnd);
	static void closeOutput(Output& output);
	void read(Output& output);
	void waitForDrain();
	void readRest();
	void end(const QString& error);

	qint64 id;
	QPointer<Channel> channel;
	QProcess* process = nullptr;
	QTimer timeout;
	// Until the process is over.
	std::shared_ptr<WorkerFiles> files;
	std::array<Output, 2> outputs = {{{.number = 1}, {.number = 2}}};
	bool stdinWanted = false;
	// The worker was told that the process does not keep up with its input.
	bool inputHeld = false;
	bool paused = false;
	bool timedOut = false;
	bool stopping = false;
	// Set once the process is over, while the last of its output is still on the way.
	bool exited = false;
	qint64 unread = 0;
	qint32 exitCode = -1;
	bool crashed = false;
	bool ended = false;
	bool waitingForDrain = false;
};

} // namespace qs::sandbox
