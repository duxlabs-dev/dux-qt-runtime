#pragma once

#include <qtypes.h>

namespace qs::sandbox {

// What one item that shows a surface has drawn of it.
struct SurfaceViewer {
	// Surface::serial() of the content its scene samples, 0 for none. Written by the render
	// thread, only while the GUI thread waits for it.
	quint64 serial = 0;
};

} // namespace qs::sandbox
