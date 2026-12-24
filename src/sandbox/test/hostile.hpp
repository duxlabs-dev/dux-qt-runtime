#pragma once

#include <qobject.h>
#include <qtmetamacros.h>

class TestHostileClient: public QObject {
	Q_OBJECT;

private slots:
	static void wellBehaved();
	static void ackOfEarlierConfigure();
	static void truncatedPool();
	static void limits_data(); // NOLINT(readability-identifier-naming)
	static void limits();
	static void protocolErrors_data(); // NOLINT(readability-identifier-naming)
	static void protocolErrors();
	static void destroyOutOfOrder();
	static void inputAfterDestroy();
	static void kickSilentClient();
	static void popups();
	static void popupSize();
	static void popupGrab();
	static void layerSurfaces();
	static void layerSurfaceLimits();
	static void layerSurfaceTeardown();
	static void floatingToplevels();
};
