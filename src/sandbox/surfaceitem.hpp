#pragma once

#include <qevent.h>
#include <qlist.h>
#include <qnamespace.h>
#include <qobject.h>
#include <qpoint.h>
#include <qpointer.h>
#include <qqmlintegration.h>
#include <qquickitem.h>
#include <qquickwindow.h>
#include <qsgnode.h>
#include <qsize.h>
#include <qstring.h>
#include <qtclasshelpermacros.h>
#include <qtmetamacros.h>

#include "surfaceviewer.hpp"

namespace qs::sandbox {

class ClientSession;
class LayerSurface; // NOLINT(cppcoreguidelines-virtual-class-destructor)
class Popup;        // NOLINT(cppcoreguidelines-virtual-class-destructor)
class PopupSet;
class Sandbox;
class Surface;  // NOLINT(cppcoreguidelines-virtual-class-destructor)
class Toplevel; // NOLINT(cppcoreguidelines-virtual-class-destructor)

///! Shows a window of a sandboxed worker.
/// Displays the window of a @@Sandbox worker whose title is @@name, and passes the pointer and
/// keyboard input the item receives on to it. The worker sees nothing of where the item is, what
/// is around it, or any input that goes elsewhere.
///
/// The item's implicit size is the window's size, in the same logical pixels. By default the
/// worker decides that size. With @@fill the worker's window follows the item's size instead.
/// What the window has outside of the item is not drawn.
///
/// Keys reach the worker while the item has active focus, which a press on it gives it unless
/// @@focusOnPress is false. To keep a key for the shell, handle it with `Keys` on the item.
///
/// The worker is told to draw only while the item is visible in a window that is being shown.
class SandboxSurface: public QQuickItem {
	Q_OBJECT;
	QML_ELEMENT;
	// clang-format off
	/// The sandbox whose window to show.
	Q_PROPERTY(qs::sandbox::Sandbox* sandbox READ sandbox WRITE setSandbox NOTIFY sandboxChanged);
	/// The title of the worker's window to show.
	Q_PROPERTY(QString name READ name WRITE setName NOTIFY nameChanged);
	/// If the worker's window exists and has drawn.
	Q_PROPERTY(bool mapped READ isMapped NOTIFY mappedChanged);
	/// Size of the worker's window. Empty until @@mapped.
	Q_PROPERTY(QSize surfaceSize READ surfaceSize NOTIFY surfaceSizeChanged);
	/// If the worker's window is told to take the size of the item. Defaults to false,
	/// which lets the worker size its window.
	Q_PROPERTY(bool fill READ fill WRITE setFill NOTIFY fillChanged);
	/// If a press on the item gives it keyboard focus. Defaults to true.
	Q_PROPERTY(bool focusOnPress READ focusOnPress WRITE setFocusOnPress NOTIFY focusOnPressChanged);
	// clang-format on

public:
	explicit SandboxSurface(QQuickItem* parent = nullptr);
	~SandboxSurface() override;
	Q_DISABLE_COPY_MOVE(SandboxSurface);

	[[nodiscard]] Sandbox* sandbox() const { return this->mSandbox; }
	void setSandbox(Sandbox* sandbox);

	[[nodiscard]] QString name() const { return this->mName; }
	void setName(const QString& name);

	[[nodiscard]] bool isMapped() const { return this->mMapped; }
	[[nodiscard]] QSize surfaceSize() const { return this->mSurfaceSize; }

	[[nodiscard]] bool fill() const { return this->mFill; }
	void setFill(bool fill);

	[[nodiscard]] bool focusOnPress() const { return this->mFocusOnPress; }
	void setFocusOnPress(bool focusOnPress);

	[[nodiscard]] bool contains(const QPointF& point) const override;

	// What setting a sandbox comes down to. For a session that no Sandbox started.
	void setSession(ClientSession* session);
	// Shows this window of the worker's, whatever its name.
	void setToplevel(Toplevel* toplevel);
	// Shows a popup of the worker's instead of a window found by its name, no larger than `most`.
	void setPopup(Popup* popup, QSize most);
	// Shows a window the worker put on the screen itself, and tells it the item's size.
	void setLayerSurface(LayerSurface* layer);

	bool eventFilter(QObject* watched, QEvent* event) override;

signals:
	void sandboxChanged();
	void nameChanged();
	void mappedChanged();
	void surfaceSizeChanged();
	void fillChanged();
	void focusOnPressChanged();

protected:
	QSGNode* updatePaintNode(QSGNode* oldNode, UpdatePaintNodeData* data) override;
	void itemChange(ItemChange change, const ItemChangeData& data) override;
	void geometryChange(const QRectF& newGeometry, const QRectF& oldGeometry) override;

	void hoverEnterEvent(QHoverEvent* event) override;
	void hoverMoveEvent(QHoverEvent* event) override;
	void hoverLeaveEvent(QHoverEvent* event) override;
	void mousePressEvent(QMouseEvent* event) override;
	void mouseMoveEvent(QMouseEvent* event) override;
	void mouseReleaseEvent(QMouseEvent* event) override;
	void mouseUngrabEvent() override;
	void wheelEvent(QWheelEvent* event) override;
	void keyPressEvent(QKeyEvent* event) override;
	void keyReleaseEvent(QKeyEvent* event) override;
	void focusInEvent(QFocusEvent* event) override;
	void focusOutEvent(QFocusEvent* event) override;

private slots:
	void onSandboxDestroyed();
	void onSessionChanged();
	void rebind();
	void onContentChanged();
	void onFrameRequested();
	void onFrameSwapped();
	void onContentSynced();
	void onShowingChanged();
	void onImportFailed();

private:
	void bind(Toplevel* toplevel, Popup* popup, LayerSurface* layer);
	void onPopupAdded(Popup* popup);
	[[nodiscard]] PopupSet* popupSet() const;
	[[nodiscard]] bool hostsPopup(const Popup* popup) const;
	void watchWindow(QQuickWindow* window);
	void updateScale();
	void updateRequestedSize();
	void updateKeyboardFocus();
	void enterPointer(const QPointF& position);
	void leavePointer();
	void leaveKeyboard();
	void scheduleFrame();
	void cancelPointer();
	// What goes with being seen and having something to show.
	void updateShown();
	[[nodiscard]] bool showing() const;
	// If there is something of the worker's to see that the user can mean.
	[[nodiscard]] bool takesInput() const { return this->mMapped && this->showing(); }
	[[nodiscard]] QPointF offsetToPixelGrid() const;
	[[nodiscard]] Surface* surface() const;

	Sandbox* mSandbox = nullptr;
	QPointer<ClientSession> session;
	QPointer<Toplevel> toplevel;
	QPointer<Popup> popup;
	QPointer<LayerSurface> layer;
	// The shell's popups for the ones open on the window.
	QList<QObject*> hostPopups;
	QPointer<Surface> boundSurface;
	QPointer<QQuickWindow> watchedWindow;
	QString mName;
	bool mMapped = false;
	QSize mSurfaceSize = QSize(0, 0);
	QSize popupBound;
	bool mFill = false;
	bool mFocusOnPress = true;
	Qt::MouseButtons pressedButtons;
	SurfaceViewer viewer;
	// Counts bind(), which can lead to another.
	int bindings = 0;
	// It gives up its window, and is to have even the same one anew.
	bool unbinding = false;
	// What this item gave the window, and no other item that shows it: only that is taken back.
	bool gavePointer = false;
	bool gaveKeyboard = false;
	// How far the content is drawn from the item's own position, to land on whole pixels.
	QPointF pixelOffset;
};

} // namespace qs::sandbox
