#pragma once

#include <qobject.h>
#include <qtmetamacros.h>

class TestHostileClient: public QObject {
	Q_OBJECT;

private slots:
	static void wellBehaved();
	static void contentSerials();
	static void ackOfEarlierConfigure();
	static void truncatedPool();
	static void sparsePool();
	static void limits_data(); // NOLINT(readability-identifier-naming)
	static void limits();
	static void withinLimits_data(); // NOLINT(readability-identifier-naming)
	static void withinLimits();
	static void viewers();
	static void lateOutput();
	static void fingerScroll();
	static void protocolErrors_data(); // NOLINT(readability-identifier-naming)
	static void protocolErrors();
	static void sharedFiles();
	static void destroyOutOfOrder();
	static void inputAfterDestroy();
	static void kickSilentClient();
	static void popups();
	static void popupSize();
	static void popupShownAgain();
	static void popupWhileHidden();
	static void popupGrab();
	static void layerSurfaces();
	static void layerSurfaceLimits();
	static void layerSurfaceTeardown();
	static void clipboardPipes_data(); // NOLINT(readability-identifier-naming)
	static void clipboardPipes();
	static void pasteOffer();
	static void floatingToplevels();
};
