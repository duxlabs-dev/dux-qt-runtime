#pragma once

#include <qjsonobject.h>
#include <qlist.h>
#include <qobject.h>
#include <qqmlapplicationengine.h>
#include <qquickwindow.h>
#include <qstring.h>
#include <qtmetamacros.h>

#include "support.hpp"

class TestLayers: public QObject {
	Q_OBJECT;

private slots:
	void initTestCase();
	void cleanupTestCase();

	void screens();
	void panel();
	void panelPopups();
	void overlayMask();
	void windowMarks();
	void geometryLimits();
	void hiddenWindows();
	void popupGrab();
	void floatingWindow();
	void windowLimit();
	void stop();
	void stopFromPopup();
	void withoutPermission();

private:
	// In the order they were made.
	[[nodiscard]] QList<QObject*> windows() const;
	[[nodiscard]] QList<QObject*> popups() const;
	[[nodiscard]] QList<QObject*> floating() const;
	[[nodiscard]] static QQuickWindow* backing(QObject* window);
	void send(const QString& name, const QJsonObject& data);

	QQmlApplicationEngine* engine = nullptr;
	QObject* sandbox = nullptr;
	Recorder events;
};
