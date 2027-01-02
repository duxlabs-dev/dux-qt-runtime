#pragma once

#include <qobject.h>
#include <qtmetamacros.h>

class TestReload: public QObject {
	Q_OBJECT;

private slots:
	static void hookMadeWhileReloading();
};
