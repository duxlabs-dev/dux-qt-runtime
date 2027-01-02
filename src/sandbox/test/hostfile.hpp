#pragma once

#include <qobject.h>
#include <qtmetamacros.h>

class TestHostFile: public QObject {
	Q_OBJECT;

private slots:
	static void nameServers_data(); // NOLINT(readability-identifier-naming)
	static void nameServers();
	static void timeZone();
	static void linkOnTheWay();
	static void directoryIsLink();
};
