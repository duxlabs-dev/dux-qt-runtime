#pragma once

#include <qpointer.h>
#include <qscreen.h>
#include <qtypes.h>

namespace qs::sandbox {

// What one item that shows a surface has drawn of it.
struct SurfaceViewer {
	// Surface::serial() of the content its scene samples, 0 for none. Written by the render
	// thread, only while the GUI thread waits for it.
	quint64 serial = 0;
	// If it is on a screen, which one, and the scale there.
	bool showing = false;
	qreal scale = 1.0;
	QPointer<QScreen> screen = {}; // NOLINT(readability-redundant-member-init)
};

} // namespace qs::sandbox
