#include "support.hpp"
#include <cstdio>
#include <utility>

#include <qjsonobject.h>
#include <qjsonvalue.h>
#include <qlogging.h>
#include <qnamespace.h>
#include <qobject.h>
#include <qobjectdefs.h>
#include <qstring.h>
#include <qtenvironmentvariables.h>
#include <qtestcase.h>
#include <qtestsupport_core.h>

void Recorder::onMessage(const QString& name, const QJsonValue& data) {
	this->messages.append({name, data.toObject()});
}

int Recorder::count(const QString& name) const {
	auto count = 0;
	for (const auto& message: this->messages) count += message.first == name ? 1 : 0;
	return count;
}

QJsonObject Recorder::last(const QString& name, const QString& window) const {
	for (auto i = this->messages.size() - 1; i >= 0; i--) {
		const auto& [said, data] = this->messages.at(i);
		if (said != name) continue;
		if (window.isEmpty() || data.value("name").toString() == window) return data;
	}

	return {};
}

QString startWorker(QObject* sandbox, Recorder& events) {
	QObject::connect(
	    sandbox,
	    SIGNAL(message(QString, QJsonValue)),
	    &events,
	    SLOT(onMessage(QString, QJsonValue)),
	    Qt::UniqueConnection
	);

	sandbox->setProperty("running", true);
	const auto ready = [sandbox] { return sandbox->property("ready").toBool(); };
	const auto over = [&] { return ready() || !sandbox->property("running").toBool(); };
	if (QTest::qWaitFor(over, 30000) && ready()) return {};

	const auto error = sandbox->property("error").toString();
	return error.isEmpty() ? QStringLiteral("the worker did not start") : error;
}

void sendTo(QObject* sandbox, const QString& name, const QJsonObject& data) {
	QMetaObject::invokeMethod(sandbox, "send", Q_ARG(QString, name), Q_ARG(QJsonValue, data));
}

QJsonObject
ask(QObject* sandbox,
    Recorder& events,
    const QString& name,
    const QJsonObject& data,
    const QString& reply) {
	events.clear();
	sendTo(sandbox, name, data);

	if (!QTest::qWaitFor([&] { return events.count(reply) != 0; }, 30000)) {
		QTest::qFail(qPrintable("No reply to " + name), __FILE__, __LINE__);
	}

	return events.last(reply);
}

PrivateHome::PrivateHome() {
	if (!this->directory.isValid()) qFatal("no temporary directory");
	qputenv("HOME", this->directory.path().toUtf8());
	qputenv("LC_ALL", "C.UTF-8");

	for (const auto* name:
	     {"XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME", "LANGUAGE"})
	{
		qunsetenv(name);
	}
}

bool useTestCompositor() {
	const auto display = qgetenv("DQR_TEST_WAYLAND_DISPLAY");

	if (display.isEmpty()) {
		printf("SKIP: DQR_TEST_WAYLAND_DISPLAY names no compositor to test on\n");
		return false;
	}

	qputenv("WAYLAND_DISPLAY", display);
	qputenv("QT_QPA_PLATFORM", "wayland");
	return true;
}
