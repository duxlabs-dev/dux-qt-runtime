#pragma once

#include <qbytearray.h>
#include <qhash.h>
#include <qjsonobject.h>
#include <qjsonvalue.h>
#include <qjsvalue.h>
#include <qlist.h>
#include <qobject.h>
#include <qqmlintegration.h>
#include <qstring.h>
#include <qtclasshelpermacros.h>
#include <qtimer.h>
#include <qtmetamacros.h>
#include <qtypes.h>

#include "../io/processcore.hpp"

namespace qs::sandbox {

class Channel;
class ProgramRelay;

// Turns this process into a sandboxed worker: reads what the shell allows it, then confines
// it for good. Runs before Qt and before any QML. Returns 0 and the entry to launch, or the
// exit code to fail with.
int prepareWorker(int argc, char** argv, QString& entry);
// Sets up what the worker needs before its entry loads. Runs once Qt does.
void workerStarted();
// Tells the shell the entry has loaded.
void workerLoaded();

// The worker's end of the connection to the shell. One per process, outliving engine reloads.
// NOLINTNEXTLINE(misc-multiple-inheritance)
class WorkerConnection
    : public QObject
    , public qs::io::process::ProcessRelay {
	Q_OBJECT;

public:
	~WorkerConnection() override;
	Q_DISABLE_COPY_MOVE(WorkerConnection);

	// Null outside of a worker, and once the application is gone.
	static WorkerConnection* instance();

	[[nodiscard]] QJsonObject context() const { return this->mContext; }
	void send(const QJsonObject& message);
	// Sends a call, which reply() answers. It fails right after this if it is too long to send.
	void call(qint64 id, const QString& name, const QJsonValue& args);
	qint64 nextCallId() { return ++this->lastCallId; }

	// The worker's processes run in the shell, if the shell lets them.
	qint64 start(
	    ProcessRelay::Listener* listener,
	    const qs::io::process::ProcessContext& context,
	    ProcessRelay::Streams streams
	) override;
	void write(qint64 handle, const QByteArray& data) override;
	void closeInput(qint64 handle) override;
	void pause(qint64 handle, bool paused) override;
	void signal(qint64 handle, qint32 signal) override;
	void stoppedHere(qint32 processId) override;
	void forget(qint64 handle) override;
	void startDetached(const qs::io::process::ProcessContext& context) override;
	[[nodiscard]] bool relays(const QList<QString>& command) const override;
	[[nodiscard]] QString callers(const QObject* owner) const override;

signals:
	void contextChanged();
	void message(const QString& name, const QJsonValue& data);
	void reply(qint64 id, bool ok, const QJsonValue& result, const QString& error);

private slots:
	void onMessage(const QJsonObject& message);
	static void onClosed();

private:
	// What a program of the shell's has yet to be sent of its input.
	struct Input {
		qint64 handle = 0;
		QByteArray data;
		bool started = false;
		// If the program keeps up.
		bool wanted = true;
		bool ended = false;
		// The listener was told to wait with more.
		bool held = false;
	};

	explicit WorkerConnection(int fd, QJsonObject context);
	Input* inputOf(qint64 handle);
	void removeInput(qint64 handle);
	void sendInputs();
	void sendPieces();

	Channel* channel;
	ProgramRelay* programs = nullptr;
	QJsonObject mContext;
	qint64 lastCallId = 0;
	// Call id to who hears about the process. Null once the listener is gone.
	QHash<qint64, ProcessRelay::Listener*> processes;
	QList<Input> inputs;
	// Runs while what was sent since it started counts.
	QTimer inputWindow;
	qsizetype windowBytes = 0;
	int windowMessages = 0;
};

///! The shell, as seen from a sandboxed worker.
/// Inside a @@Sandbox worker this is the only way to reach anything outside of it.
/// The shell decides what each call may do; a call it does not allow fails.
///
/// ```qml
/// Text {
///   text: SandboxHost.context.greeting ?? ""
///
///   Component.onCompleted: SandboxHost.call("notify", { text: "hello" }, (result, error) => {
///     if (error) console.warn("refused:", error);
///   })
/// }
/// ```
class SandboxHost: public QObject {
	Q_OBJECT;
	QML_ELEMENT;
	QML_SINGLETON;
	// clang-format off
	/// If this process is a sandboxed worker. Everything else here does nothing if not.
	Q_PROPERTY(bool connected READ isConnected CONSTANT);
	/// The data the shell set as @@Sandbox.context.
	Q_PROPERTY(QJsonObject context READ context NOTIFY contextChanged);
	// clang-format on

public:
	explicit SandboxHost(QObject* parent = nullptr);

	/// Ask the shell to do something. `callback(result, error)` is called with the shell's
	/// answer; `error` is a string if the shell refused or the call failed, undefined otherwise.
	Q_INVOKABLE void call(
	    const QString& name,
	    const QJsonValue& args = QJsonValue(),
	    const QJSValue& callback = QJSValue()
	);
	/// Send a message to the shell, received as @@Sandbox.message(s).
	Q_INVOKABLE static void send(const QString& name, const QJsonValue& data = QJsonValue());

	[[nodiscard]] static bool isConnected();
	[[nodiscard]] static QJsonObject context();

signals:
	/// The shell sent a message with @@Sandbox.send().
	void message(const QString& name, const QJsonValue& data);
	void contextChanged();

private slots:
	void onReply(qint64 id, bool ok, const QJsonValue& result, const QString& error);

private:
	QHash<qint64, QJSValue> callbacks;
};

} // namespace qs::sandbox
