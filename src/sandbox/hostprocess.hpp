#pragma once

#include <array>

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

// A process the shell runs on a worker's behalf. Its output goes to the worker as it comes,
// no faster than the worker takes it, and the worker's writes and signals reach it.
class HostProcess: public QObject {
	Q_OBJECT;

public:
	struct Options {
		QList<QString> command;
		QVariantMap environment;
		bool clearEnvironment = false;
		QString workingDirectory;
		// Milliseconds the process gets, 0 for as long as the worker runs.
		int timeout = 0;
		bool stdoutWanted = false;
		bool stderrWanted = false;
		bool stdinWanted = false;
	};

	explicit HostProcess(qint64 id, Channel* channel, QObject* parent);
	~HostProcess() override;
	Q_DISABLE_COPY_MOVE(HostProcess);

	void start(const Options& options);
	void write(const QByteArray& data);
	void closeInput();
	void signal(qint32 signal);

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

private:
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
	std::array<Output, 2> outputs = {{{.number = 1}, {.number = 2}}};
	bool stdinWanted = false;
	bool timedOut = false;
	// Set once the process is over, while the last of its output is still on the way.
	bool exited = false;
	qint64 unread = 0;
	qint32 exitCode = -1;
	bool crashed = false;
	bool ended = false;
	bool waitingForDrain = false;
};

} // namespace qs::sandbox
