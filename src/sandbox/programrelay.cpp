#include "programrelay.hpp"
#include <array>
#include <cerrno>
#include <csignal> // NOLINT
#include <cstdint>
#include <utility>

#include <fcntl.h>
#include <qalgorithms.h>
#include <qbytearray.h>
#include <qfile.h>
#include <qlist.h>
#include <qlogging.h>
#include <qloggingcategory.h>
#include <qminmax.h>
#include <qobject.h>
#include <qsocketnotifier.h>
#include <qstring.h>
#include <qtypes.h>
#include <qvariant.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <unistd.h>

#include "../core/logcat.hpp"
#include "../io/processcore.hpp"
#include "program.hpp"

namespace qs::sandbox {

using qs::io::process::ProcessContext;
using qs::io::process::ProcessRelay;

namespace {
QS_LOGGING_CATEGORY(logRelay, "quickshell.sandbox.programs", QtWarningMsg);

// The programs of a worker's scripts that may wait for the shell at once.
constexpr int MAX_CALLS = 64;
// A command line longer than this the shell would not take either.
constexpr qint64 MAX_REQUEST = 256LL * 1024;
// Output waits here while the program that asked does not read it, and from the first of these
// on with the shell's program.
constexpr qsizetype PAUSE_UNSENT = static_cast<qsizetype>(1024) * 1024;
constexpr qsizetype MAX_UNSENT = static_cast<qsizetype>(8) * 1024 * 1024;
// Input for the shell in one window of this many milliseconds. About a third of what it takes,
// which leaves the rest to the plugin's own messages.
constexpr int INPUT_WINDOW = 100;
constexpr qsizetype WINDOW_BYTES = static_cast<qsizetype>(400) * 1024;
constexpr int WINDOW_MESSAGES = 100;
// Milliseconds between looks at whether a program that asked was stopped.
constexpr int STOP_CHECK = 500;

QByteArray frame(char type, const QByteArray& data) {
	const auto size = static_cast<uint32_t>(data.size());
	QByteArray bytes(1, type);
	for (auto i = 0; i < 4; i++) bytes.append(static_cast<char>((size >> (8 * i)) & 0xff));
	return bytes + data;
}

// A file of a call, if it is the kind it should be. Never waits for the other end of a pipe.
int openFile(int dir, const char* name, int flags, mode_t type) {
	const auto fd = openat(dir, name, flags | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC); // NOLINT
	if (fd == -1) return -1;

	struct stat info = {};
	if (fstat(fd, &info) == 0 && (info.st_mode & S_IFMT) == type) return fd;
	close(fd);
	return -1;
}
} // namespace

bool ProgramRelay::prepare() {
	return (mkdir(RELAY_DIR, 0700) == 0 || errno == EEXIST)
	    && (mkfifo(RELAY_PIPE, 0600) == 0 || errno == EEXIST);
}

ProgramRelay::ProgramRelay(ProcessRelay* relay, QObject* parent): QObject(parent), relay(relay) {
	this->dir = ::open(RELAY_DIR, O_PATH | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC); // NOLINT
	// Open for writing as well, so that it does not end with the first program that is done.
	const auto fd = openFile(AT_FDCWD, RELAY_PIPE, O_RDWR, S_IFIFO);

	if (fd == -1) {
		qCWarning(logRelay) << "Scripts of this worker cannot reach the shell's programs.";
		return;
	}

	this->notifier = new QSocketNotifier(fd, QSocketNotifier::Read, this);
	QObject::connect(this->notifier, &QSocketNotifier::activated, this, &ProgramRelay::onRequests);

	this->inputWindow.setSingleShot(true);
	this->inputWindow.setInterval(INPUT_WINDOW);
	QObject::connect(&this->inputWindow, &QTimer::timeout, this, &ProgramRelay::updateInputs);

	this->stopCheck.setInterval(STOP_CHECK);
	QObject::connect(&this->stopCheck, &QTimer::timeout, this, &ProgramRelay::passStops);
}

ProgramRelay::~ProgramRelay() {
	const auto calls = this->calls;
	qDeleteAll(calls);

	if (this->notifier) {
		this->notifier->setEnabled(false);
		close(static_cast<int>(this->notifier->socket()));
	}

	if (this->dir != -1) close(this->dir);
}

void ProgramRelay::onRequests() {
	std::array<char, 4096> data {};
	const auto count = read(static_cast<int>(this->notifier->socket()), data.data(), data.size());
	if (count <= 0) return;
	this->buffer.append(data.data(), count);

	for (auto end = this->buffer.indexOf('\n'); end != -1; end = this->buffer.indexOf('\n')) {
		const auto line = this->buffer.first(end);
		this->buffer.remove(0, end + 1);
		if (line.size() == RELAY_SIGNAL_LENGTH) this->signal(line);
		else this->open(line);
	}

	if (this->buffer.size() > RELAY_SIGNAL_LENGTH) this->buffer.clear();
}

void ProgramRelay::signal(const QByteArray& line) {
	const auto name = line.first(RELAY_CALL_LENGTH);

	for (auto* call: std::as_const(this->calls)) {
		if (call->name != name) continue;
		call->signal(line.sliced(RELAY_CALL_LENGTH).toInt());
		return;
	}
}

void ProgramRelay::passStops() {
	if (this->calls.isEmpty()) this->stopCheck.stop();
	for (auto* call: std::as_const(this->calls)) call->passStop();
}

void ProgramRelay::open(const QByteArray& name) {
	if (name.size() != RELAY_CALL_LENGTH || !name.startsWith(RELAY_CALL_PREFIX) || name.contains('/'))
		return;

	// NOLINTNEXTLINE(cppcoreguidelines-pro-type-vararg)
	const auto dir =
	    openat(this->dir, name.constData(), O_PATH | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC);
	if (dir == -1) return;

	const auto request = openFile(dir, "request", O_RDONLY, S_IFREG);
	const auto input = openFile(dir, "in", O_RDONLY, S_IFIFO);
	// Fails for a program that is gone already.
	const auto output = openFile(dir, "out", O_WRONLY, S_IFIFO);

	// The program takes this as the sign that the pipes are open here.
	for (const auto* file: {"request", "in", "out"}) unlinkat(dir, file, 0);
	close(dir);
	unlinkat(this->dir, name.constData(), AT_REMOVEDIR);

	QByteArray text;

	if (request != -1) {
		QFile file;
		if (file.open(request, QFile::ReadOnly, QFile::AutoCloseHandle)) {
			text = file.read(MAX_REQUEST + 1);
		} else close(request);
	}

	auto fields = text.split('\0');
	// It ends in one too.
	fields.removeLast();

	QString error;
	if (text.size() > MAX_REQUEST) error = QStringLiteral("the command line is too long");
	else if (fields.size() < 4) error = QStringLiteral("no command to run");
	else if (this->calls.size() >= MAX_CALLS) error = QStringLiteral("too many programs at once");
	else if (input == -1) error = QStringLiteral("its input cannot be opened");

	if (output == -1 || !error.isEmpty()) {
		if (output != -1) {
			// The pipe is new, and has room for this.
			const auto answer =
			    frame(FRAME_STDERR, error.toUtf8() + '\n') + frame(FRAME_EXIT, QByteArray(1, 126));
			(void) write(output, answer.constData(), answer.size());
			close(output);
		}

		if (input != -1) close(input);
		return;
	}

	auto* call = new ProgramCall(this, name, fields.at(2).toInt(), input, output);
	if (!this->stopCheck.isActive()) this->stopCheck.start();

	QList<QString> callers;
	for (const auto& file: fields.at(0).split('\n')) {
		if (!file.isEmpty()) callers.append(QString::fromUtf8(file));
	}

	QList<QString> command;
	for (const auto& argument: fields.sliced(3)) command.append(QString::fromUtf8(argument));

	// By its name, whatever the script called it by: the file it started is only a stand-in.
	command.first() = command.first().sliced(command.first().lastIndexOf('/') + 1);

	ProcessContext context(command);
	context.setWorkingDirectory(QString::fromUtf8(fields.at(1)));
	call->start(callers, context);
}

void ProgramRelay::countInput(qsizetype bytes) {
	if (!this->inputWindow.isActive()) {
		this->windowBytes = 0;
		this->windowMessages = 0;
		this->inputWindow.start();
	}

	this->windowBytes += bytes;
	this->windowMessages++;
	if (!this->takesInput()) this->updateInputs();
}

bool ProgramRelay::takesInput() const {
	return !this->inputWindow.isActive()
	    || (this->windowBytes < WINDOW_BYTES && this->windowMessages < WINDOW_MESSAGES);
}

void ProgramRelay::updateInputs() {
	for (auto* call: std::as_const(this->calls)) call->updateInput();
}

ProgramCall::ProgramCall(ProgramRelay* parent, QByteArray name, qint32 pid, int input, int output)
    : QObject(parent)
    , owner(parent)
    , name(std::move(name))
    , pid(pid)
    , input(input)
    , output(output)
    , inputNotifier(input, QSocketNotifier::Read)
    , outputNotifier(output, QSocketNotifier::Write)
    , goneNotifier(output, QSocketNotifier::Exception) {
	this->outputNotifier.setEnabled(false);
	this->updateInput();
	parent->calls.append(this);

	QObject::connect(&this->inputNotifier, &QSocketNotifier::activated, this, &ProgramCall::onInput);
	QObject::connect(
	    &this->outputNotifier,
	    &QSocketNotifier::activated,
	    this,
	    &ProgramCall::onWritable
	);
	QObject::connect(&this->goneNotifier, &QSocketNotifier::activated, this, &ProgramCall::end);
}

ProgramCall::~ProgramCall() {
	this->owner->calls.removeOne(this);
	this->inputNotifier.setEnabled(false);
	this->outputNotifier.setEnabled(false);
	this->goneNotifier.setEnabled(false);
	close(this->input);
	close(this->output);
}

void ProgramCall::start(const QList<QString>& callers, const ProcessContext& context) {
	// Where WorkerConnection looks for whose code it is.
	this->setProperty("callers", QVariant::fromValue(callers));

	this->handle = this->owner->relay->start(
	    this,
	    context,
	    {.stdoutWanted = true, .stderrWanted = true, .stdinWanted = true}
	);
}

// The shell keeps what comes before that, and may ask the user first.
void ProgramCall::relayStarted(qint64 /*processId*/) {
	this->started = true;
	if (this->inputWanted) this->send(FRAME_INPUT_WANTED, {});
	this->updateInput();
}

void ProgramCall::relayInputWanted(bool wanted) {
	this->inputWanted = wanted;
	this->updateInput();
}

void ProgramCall::signal(qint32 signal) {
	// NOLINTNEXTLINE(misc-include-cleaner)
	if (signal == SIGCONT) this->stopped = false;
	if (this->handle != 0) this->owner->relay->signal(this->handle, signal);
}

// Nothing tells of a SIGSTOP. The program passes on the SIGCONT after it like any other signal.
void ProgramCall::passStop() {
	if (!this->started) return;
	QFile file(QStringLiteral("/proc/%1/stat").arg(this->pid));
	if (!file.open(QFile::ReadOnly)) return;

	// The state comes after the name, which can have anything in it.
	const auto stat = file.readAll();
	const auto stopped = stat.sliced(stat.lastIndexOf(')') + 1).startsWith(" T");
	if (stopped && !this->stopped) this->signal(SIGSTOP); // NOLINT(misc-include-cleaner)
	this->stopped = stopped;
}

void ProgramCall::updateInput() {
	this->inputNotifier.setEnabled(
	    this->handle != 0 && this->started && this->inputWanted && this->owner->takesInput()
	);
}

void ProgramCall::relayOutput(bool isStderr, const QByteArray& data) {
	for (qsizetype start = 0; start < data.size(); start += FRAME_MAX) {
		const auto size = qMin<qsizetype>(FRAME_MAX, data.size() - start);
		this->send(isStderr ? FRAME_STDERR : FRAME_STDOUT, data.sliced(start, size));
	}
}

void ProgramCall::relayFinished(qint32 exitCode, bool crashed, const QString& error) {
	this->handle = 0;
	this->finished = true;
	if (!error.isEmpty()) this->send(FRAME_STDERR, error.left(1024).toUtf8() + '\n');

	// Of one that a signal ended, the exit code is the signal.
	const auto code = !error.isEmpty() ? 126 : crashed ? 128 + (exitCode & 0x7f) : exitCode;
	this->send(FRAME_EXIT, QByteArray(1, static_cast<char>(code)));
}

void ProgramCall::send(char type, const QByteArray& data) {
	this->unsent.append(frame(type, data));

	if (this->unsent.size() > MAX_UNSENT) {
		this->end();
		return;
	}

	this->outputNotifier.setEnabled(true);
	if (this->paused || this->handle == 0 || this->unsent.size() < PAUSE_UNSENT) return;
	this->paused = true;
	this->owner->relay->pause(this->handle, true);
}

void ProgramCall::onWritable() {
	const auto count = write(this->output, this->unsent.constData(), this->unsent.size());
	if (count == -1 && (errno == EAGAIN || errno == EINTR)) return;

	if (count <= 0) {
		this->end();
		return;
	}

	this->unsent.remove(0, count);

	if (this->paused && this->handle != 0 && this->unsent.size() < PAUSE_UNSENT / 2) {
		this->paused = false;
		this->owner->relay->pause(this->handle, false);
	}

	if (!this->unsent.isEmpty()) return;
	this->outputNotifier.setEnabled(false);
	if (this->finished) this->end();
}

void ProgramCall::onInput() {
	std::array<char, FRAME_MAX> data {};
	const auto count = read(this->input, data.data(), data.size());
	if (count == -1 && (errno == EAGAIN || errno == EINTR)) return;

	// The program that asked is gone: killed, or its output is no longer wanted.
	if (count <= 0) {
		this->end();
		return;
	}

	if (this->handle == 0) return;
	this->received.append(data.data(), count);

	QByteArray text;
	auto ended = false;
	qsizetype at = 0;

	while (this->received.size() - at >= FRAME_HEAD) {
		uint32_t size = 0;
		for (auto i = 0; i < 4; i++) {
			const auto byte = static_cast<unsigned char>(this->received.at(at + i + 1));
			size |= static_cast<uint32_t>(byte) << (8 * i);
		}

		if (size > FRAME_MAX) {
			this->end();
			return;
		}

		if (this->received.size() - at < FRAME_HEAD + static_cast<qsizetype>(size)) break;
		const auto type = this->received.at(at);
		if (type == FRAME_INPUT) text.append(this->received.sliced(at + FRAME_HEAD, size));
		else if (type == FRAME_INPUT_END) ended = true;
		at += FRAME_HEAD + static_cast<qsizetype>(size);
	}

	this->received.remove(0, at);

	if (!text.isEmpty()) {
		this->owner->relay->write(this->handle, text);
		this->owner->countInput(text.size());
	}

	if (ended) this->owner->relay->closeInput(this->handle);
}

void ProgramCall::end() {
	this->inputNotifier.setEnabled(false);
	this->outputNotifier.setEnabled(false);
	this->goneNotifier.setEnabled(false);

	if (this->handle != 0) {
		this->owner->relay->forget(this->handle);
		this->handle = 0;
	}

	this->deleteLater();
}

} // namespace qs::sandbox
