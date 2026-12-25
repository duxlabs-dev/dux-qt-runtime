#pragma once

#include <qobject.h>
#include <qquickwindow.h>
#include <qtmetamacros.h>

// The buffers are made from plain memory, so this runs without a GPU. It needs a compositor,
// /dev/udmabuf and an EGL that imports dmabufs.
class TestDmabuf: public QObject {
	Q_OBJECT;

private slots:
	void initTestCase();
	void cleanupTestCase();

	void rendersBuffer();
	static void releaseWhenUnused_data(); // NOLINT(readability-identifier-naming)
	void releaseWhenUnused();
	static void invalidBuffers_data(); // NOLINT(readability-identifier-naming)
	static void invalidBuffers();
	static void multiPlaneBuffer();
	static void hiddenWithoutGpu();

private:
	QQuickWindow* window = nullptr;
};
