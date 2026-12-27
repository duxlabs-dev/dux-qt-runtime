#pragma once

#include <qpoint.h>
#include <qquickrendercontrol.h>
#include <qtmetamacros.h>
#include <qwindow.h>

namespace qs::window {

// Platform render loop, created by the registered factory.
class WindowRenderControl: public QQuickRenderControl {
	Q_OBJECT;

public:
	static void setEnabled(bool enabled);
	// Leaves finding out if the renderer is fit for it, which loads the graphics driver, to the
	// first window.
	static void enableWithFirstWindow();
	static bool enabled();
	static void setFactory(WindowRenderControl* (*factory)(), bool (*usable)());
	static WindowRenderControl* create();

	QWindow* renderWindow(QPoint* offset) override;

	// Commit surface state even without a repaint; see WaylandRenderControl::commitWithoutFrame().
	virtual void requestCommit() = 0;

signals:
	// Surface state was committed, with a new buffer if `buffer` is set.
	void committed(bool buffer);
};

} // namespace qs::window
