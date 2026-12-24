#pragma once

#include <qbytearray.h>
#include <qlist.h>
#include <qmap.h>
#include <qobject.h>
#include <qpointer.h>
#include <qprocess.h>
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
	void pump();

private:
	bool pumpStream(QProcess::ProcessChannel stream);
	void end(qint32 exitCode, bool crashed, const QString& error);

	qint64 id;
	QPointer<Channel> channel;
	QProcess* process = nullptr;
	QTimer timeout;
	bool stdoutWanted = false;
	bool stderrWanted = false;
	bool timedOut = false;
	bool ended = false;
	bool waitingForDrain = false;
};

} // namespace qs::sandbox
