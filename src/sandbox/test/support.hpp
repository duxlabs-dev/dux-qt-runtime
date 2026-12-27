#pragma once

#include <utility>

#include <qjsonobject.h>
#include <qjsonvalue.h>
#include <qlist.h>
#include <qobject.h>
#include <qstring.h>
#include <qtemporarydir.h>
#include <qtmetamacros.h>

// Records the messages of a worker.
class Recorder: public QObject {
	Q_OBJECT;

public:
	[[nodiscard]] int count(const QString& name) const;
	// The newest message of that name, and about that window if one is given.
	[[nodiscard]] QJsonObject last(const QString& name, const QString& window = {}) const;
	void clear() { this->messages.clear(); }

public slots:
	void onMessage(const QString& name, const QJsonValue& data);

private:
	QList<std::pair<QString, QJsonObject>> messages;
};

// Starts a Sandbox and waits for its worker. Returns the error if it does not come up.
QString startWorker(QObject* sandbox, Recorder& events);
void sendTo(QObject* sandbox, const QString& name, const QJsonObject& data = {});

// Sends a message and waits for the reply. The test fails if there is none.
QJsonObject
ask(QObject* sandbox,
    Recorder& events,
    const QString& name,
    const QJsonObject& data,
    const QString& reply);

// Moves HOME to an empty directory for as long as the test runs, and fixes the locale. To be
// made before the application, which reads both.
class PrivateHome {
public:
	PrivateHome();

private:
	QTemporaryDir directory;
};

// Connects the test to the compositor in DQR_TEST_WAYLAND_DISPLAY, never to the one of the
// session it is run from: the tests open panels and take the keyboard.
[[nodiscard]] bool useTestCompositor();
