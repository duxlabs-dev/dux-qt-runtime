#pragma once

#include <qbytearray.h>
#include <qhash.h>
#include <qlist.h>
#include <qobject.h>
#include <qsocketnotifier.h>
#include <qstring.h>
#include <qtclasshelpermacros.h>
#include <qtimer.h>
#include <qtmetamacros.h>
#include <qtypes.h>

#include "../io/processcore.hpp"

namespace qs::sandbox {

class ProgramCall;

// The worker's end of the programs that a script in the sandbox starts and the shell runs.
//
// The first directory on the sandbox's PATH has a file for each of Sandbox.hostPrograms, which
// is the worker's own small program under that name (relayProgram() in program.cpp). It leaves
// what it was started with in a directory here, says so on a named pipe, and passes on its
// input, output and exit code over two more, and the signals it gets over the first. What it asks
// for goes to the shell as the same `process` request a Process of the plugin makes, so the shell
// decides about it the same way.
//
// A SIGSTOP is only passed on if the plugin sent it with Process.signal(): the program does not
// see it, and nothing tells the worker of one that a script sent.
class ProgramRelay: public QObject {
	Q_OBJECT;

public:
	// Runs before the worker starts anything that could look for it.
	static bool prepare();

	explicit ProgramRelay(qs::io::process::ProcessRelay* relay, QObject* parent = nullptr);
	~ProgramRelay() override;
	Q_DISABLE_COPY_MOVE(ProgramRelay);

	// A process of the sandbox was stopped, which may be one that asked.
	void passStop(qint32 processId);

private slots:
	void onRequests();
	void updateInputs();

private:
	void open(const QByteArray& name);
	void signal(const QByteArray& line);
	// Counts input that goes to the shell, which closes the connection of a worker that sends
	// too much at once.
	void countInput(qsizetype bytes);
	[[nodiscard]] bool takesInput() const;

	qs::io::process::ProcessRelay* relay;
	// The directory the calls are in.
	int dir = -1;
	QSocketNotifier* notifier = nullptr;
	QByteArray buffer;
	QList<ProgramCall*> calls;
	// Runs while what was sent since it started counts.
	QTimer inputWindow;
	qsizetype windowBytes = 0;
	int windowMessages = 0;

	friend class ProgramCall;
};

// One such program, from when it asks until it is over on either side.
// NOLINTNEXTLINE(misc-multiple-inheritance)
class ProgramCall
    : public QObject
    , public qs::io::process::ProcessRelay::Listener {
	Q_OBJECT;

public:
	explicit ProgramCall(ProgramRelay* parent, QByteArray name, qint32 pid, int input, int output);
	~ProgramCall() override;
	Q_DISABLE_COPY_MOVE(ProgramCall);

	void start(const QList<QString>& callers, const qs::io::process::ProcessContext& context);

	void relayStarted(qint64 processId) override;
	void relayOutput(bool isStderr, const QByteArray& data) override;
	void relayFinished(qint32 exitCode, bool crashed, const QString& error) override;
	void relayInputWanted(bool wanted) override;
	[[nodiscard]] const QObject* relayOwner() const override { return this; }

private slots:
	void onInput();
	void onWritable();
	void end();

private:
	void send(char type, const QByteArray& data);
	void updateInput();
	void signal(qint32 signal);

	ProgramRelay* owner;
	// Of the call's directory.
	QByteArray name;
	// Of the program that asked, in the sandbox.
	qint32 pid;
	qint64 handle = 0;
	int input;
	int output;
	QSocketNotifier inputNotifier;
	QSocketNotifier outputNotifier;
	// Tells that the program that asked is gone, also while neither of the others is on.
	QSocketNotifier goneNotifier;
	QByteArray received;
	QByteArray unsent;
	bool started = false;
	bool inputWanted = true;
	bool paused = false;
	bool finished = false;

	friend class ProgramRelay;
};

} // namespace qs::sandbox
