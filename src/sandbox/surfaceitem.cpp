#include "surfaceitem.hpp"
#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <memory>
#include <utility>
#include <vector>

#include <qevent.h>
#include <qguiapplication.h>
#include <qimage.h>
#include <qinputdevice.h>
#include <qlist.h>
#include <qlogging.h>
#include <qloggingcategory.h>
#include <qmath.h>
#include <qnamespace.h>
#include <qnumeric.h>
#include <qobject.h>
#include <qpoint.h>
#include <qpointer.h>
#include <qqml.h>
#include <qqmlcomponent.h>
#include <qqmlcontext.h>
#include <qqmlengine.h>
#include <qquickitem.h>
#include <qquickwindow.h>
#include <qrect.h>
#include <qscreen.h>
#include <qsgimagenode.h>
#include <qsgnode.h>
#include <qsgtexture.h>
#include <qsize.h>
#include <qstring.h>
#include <qtmetamacros.h>
#include <qtypes.h>
#include <qurl.h>
#include <qwayland-server-xdg-shell.h>

#include "../core/generation.hpp"
#include "../core/logcat.hpp"
#include "../core/popupanchor.hpp"
#include "../core/types.hpp"
#include "../window/popupwindow.hpp"
#include "../window/proxywindow.hpp"
#include "compositor.hpp"
#include "layershell.hpp"
#ifdef QS_SANDBOX_DMABUF
#include "../wayland/buffer/manager.hpp"
#include "../wayland/buffer/qsg.hpp"
#include "dmabuf.hpp"
#endif
#include "sandbox.hpp"
#include "seat.hpp"
#include "surface.hpp"
#include "xdgshell.hpp"

namespace qs::sandbox {

namespace {
QS_LOGGING_CATEGORY(logSurface, "quickshell.sandbox.surface", QtWarningMsg);
// Linux key codes for the keys of a US layout, for hosts whose key events carry no scan code.
constexpr auto KEY_CODES = std::to_array<std::pair<int, uint32_t>>({
    {Qt::Key_Escape, 1},
    {Qt::Key_1, 2},
    {Qt::Key_2, 3},
    {Qt::Key_3, 4},
    {Qt::Key_4, 5},
    {Qt::Key_5, 6},
    {Qt::Key_6, 7},
    {Qt::Key_7, 8},
    {Qt::Key_8, 9},
    {Qt::Key_9, 10},
    {Qt::Key_0, 11},
    {Qt::Key_Minus, 12},
    {Qt::Key_Equal, 13},
    {Qt::Key_Backspace, 14},
    {Qt::Key_Tab, 15},
    {Qt::Key_Q, 16},
    {Qt::Key_W, 17},
    {Qt::Key_E, 18},
    {Qt::Key_R, 19},
    {Qt::Key_T, 20},
    {Qt::Key_Y, 21},
    {Qt::Key_U, 22},
    {Qt::Key_I, 23},
    {Qt::Key_O, 24},
    {Qt::Key_P, 25},
    {Qt::Key_BracketLeft, 26},
    {Qt::Key_BracketRight, 27},
    {Qt::Key_Return, 28},
    {Qt::Key_Control, 29},
    {Qt::Key_A, 30},
    {Qt::Key_S, 31},
    {Qt::Key_D, 32},
    {Qt::Key_F, 33},
    {Qt::Key_G, 34},
    {Qt::Key_H, 35},
    {Qt::Key_J, 36},
    {Qt::Key_K, 37},
    {Qt::Key_L, 38},
    {Qt::Key_Semicolon, 39},
    {Qt::Key_Apostrophe, 40},
    {Qt::Key_QuoteLeft, 41},
    {Qt::Key_Shift, 42},
    {Qt::Key_Backslash, 43},
    {Qt::Key_Z, 44},
    {Qt::Key_X, 45},
    {Qt::Key_C, 46},
    {Qt::Key_V, 47},
    {Qt::Key_B, 48},
    {Qt::Key_N, 49},
    {Qt::Key_M, 50},
    {Qt::Key_Comma, 51},
    {Qt::Key_Period, 52},
    {Qt::Key_Slash, 53},
    {Qt::Key_Alt, 56},
    {Qt::Key_Space, 57},
    {Qt::Key_CapsLock, 58},
    {Qt::Key_F1, 59},
    {Qt::Key_F2, 60},
    {Qt::Key_F3, 61},
    {Qt::Key_F4, 62},
    {Qt::Key_F5, 63},
    {Qt::Key_F6, 64},
    {Qt::Key_F7, 65},
    {Qt::Key_F8, 66},
    {Qt::Key_F9, 67},
    {Qt::Key_F10, 68},
    {Qt::Key_F11, 87},
    {Qt::Key_F12, 88},
    {Qt::Key_Enter, 96},
    {Qt::Key_Home, 102},
    {Qt::Key_Up, 103},
    {Qt::Key_PageUp, 104},
    {Qt::Key_Left, 105},
    {Qt::Key_Right, 106},
    {Qt::Key_End, 107},
    {Qt::Key_Down, 108},
    {Qt::Key_PageDown, 109},
    {Qt::Key_Insert, 110},
    {Qt::Key_Delete, 111},
    {Qt::Key_Meta, 125},
});

// The keys a text field pastes on. Spelled out, as the shell's platform theme may have others.
bool isPaste(const QKeyEvent* event) {
	const auto modifiers = event->modifiers() & ~(Qt::KeypadModifier | Qt::GroupSwitchModifier);

	switch (event->key()) {
	case Qt::Key_V: return (modifiers & ~Qt::ShiftModifier) == Qt::ControlModifier;
	case Qt::Key_Insert: return modifiers == Qt::ShiftModifier;
	case Qt::Key_Paste: return modifiers == Qt::NoModifier;
	default: return false;
	}
}

// 0 if the key cannot be sent.
uint32_t keyCode(const QKeyEvent* event) {
	// Wayland and X11 both report the key code offset by 8.
	const auto scanCode = event->nativeScanCode();
	if (scanCode >= 8) return scanCode - 8;

	for (const auto& [key, code]: KEY_CODES) {
		if (key == event->key()) return code;
	}

	return 0;
}

Seat* seat() { return Compositor::instance()->seat(); }
} // namespace

SandboxSurface::SandboxSurface(QQuickItem* parent): QQuickItem(parent) {
	this->setFlag(QQuickItem::ItemHasContents);
	// The worker's window is drawn at the size the worker gave it, which is not the item's to
	// say. What of it falls outside of the item is not drawn.
	this->setClip(true);
	this->setAcceptHoverEvents(true);
	this->setAcceptedMouseButtons(Qt::AllButtons);
}

SandboxSurface::~SandboxSurface() { this->bind(nullptr, nullptr, nullptr); }

Surface* SandboxSurface::surface() const {
	return this->toplevel || this->popup || this->layer ? this->boundSurface.data() : nullptr;
}

bool SandboxSurface::showing() const {
	auto* window = this->window();
	if (!window || !window->isVisible() || !this->isVisible()) return false;

	const auto* session = this->layer && this->boundSurface ? this->boundSurface->session() : nullptr;
	return !session || !session->windowsHidden();
}

void SandboxSurface::setSandbox(Sandbox* sandbox) {
	if (sandbox == this->mSandbox) return;

	if (this->mSandbox) QObject::disconnect(this->mSandbox, nullptr, this, nullptr);
	this->mSandbox = sandbox;

	if (sandbox) {
		QObject::connect(sandbox, &QObject::destroyed, this, &SandboxSurface::onSandboxDestroyed);

		QObject::connect(sandbox, &Sandbox::sessionChanged, this, &SandboxSurface::onSessionChanged);
	}

	this->onSessionChanged();
	emit this->sandboxChanged();
}

void SandboxSurface::onSandboxDestroyed() {
	this->mSandbox = nullptr;
	this->onSessionChanged();
	emit this->sandboxChanged();
}

void SandboxSurface::onSessionChanged() {
	this->setSession(this->mSandbox ? this->mSandbox->session() : nullptr);
}

void SandboxSurface::setSession(ClientSession* session) {
	if (session != this->session) {
		if (this->session) QObject::disconnect(this->session, nullptr, this, nullptr);
		this->session = session;

		if (session) {
			QObject::connect(session, &ClientSession::toplevelsChanged, this, &SandboxSurface::rebind);
		}
	}

	this->rebind();
}

void SandboxSurface::setName(const QString& name) {
	if (name == this->mName) return;
	this->mName = name;
	this->rebind();
	emit this->nameChanged();
}

void SandboxSurface::rebind() {
	this->setToplevel(this->session ? this->session->toplevelNamed(this->mName) : nullptr);
}

void SandboxSurface::setToplevel(Toplevel* toplevel) {
	if (this->unbinding || toplevel != this->toplevel) this->bind(toplevel, nullptr, nullptr);
}

void SandboxSurface::setPopup(Popup* popup, QSize most) {
	this->popupBound = most;
	if (popup != this->popup) this->bind(nullptr, popup, nullptr);
}

void SandboxSurface::setLayerSurface(LayerSurface* layer) {
	if (layer != this->layer) this->bind(nullptr, nullptr, layer);
}

// The item shows one window of the worker: a toplevel found by its name, or a popup or a
// layer surface it was handed.
void SandboxSurface::bind(Toplevel* toplevel, Popup* popup, LayerSurface* layer) {
	const auto binding = ++this->bindings;

	if (auto* surface = this->boundSurface.data()) {
		this->viewer.serial = 0;
		surface->removeViewer(&this->viewer);
		this->cancelPointer();
		this->leaveKeyboard();
		QObject::disconnect(surface, nullptr, this, nullptr);

		if (this->layer && surface->session()) {
			QObject::disconnect(surface->session(), nullptr, this, nullptr);
		}
	}

	this->gavePointer = false;
	this->gaveKeyboard = false;

	if (this->toplevel) {
		QObject::disconnect(this->toplevel, nullptr, this, nullptr);
		QObject::disconnect(this->toplevel->popupSet(), nullptr, this, nullptr);
		this->toplevel->releaseRequestedSize(this);
	}

	if (this->popup) QObject::disconnect(this->popup, nullptr, this, nullptr);

	if (this->layer) {
		QObject::disconnect(this->layer, nullptr, this, nullptr);
		QObject::disconnect(this->layer->popupSet(), nullptr, this, nullptr);
	}

	// Another item that shows the window can open these again.
	QList<QPointer<Popup>> left;
	const QPointer<PopupSet> leftBy = this->popupSet();

	this->unbinding = true;

	// Not at once: this can be the answer to a click on something of the shell's in one of them.
	for (auto* window: std::exchange(this->hostPopups, {})) {
		auto* content = window->findChild<SandboxSurface*>(QStringLiteral("content"));

		if (auto* open = content->popup.data()) {
			QObject::disconnect(window, nullptr, open, nullptr);
			open->hostWindow = nullptr;
			// It took the keyboard for a press on this item.
			if (open->wantsGrab()) open->dismiss();
			else left.append(open);
		}

		content->setPopup(nullptr, QSize());
		window->deleteLater();
	}

	this->unbinding = false;

	const auto letOthersOpen = [&] {
		for (const auto& open: std::as_const(left)) {
			if (open && leftBy && !open->isDismissed()) emit leftBy->added(open);
		}
	};

	// What heard of a popup that closed gave the item another window already.
	if (binding != this->bindings) {
		letOthersOpen();
		return;
	}

	this->toplevel = toplevel;
	this->popup = popup;
	this->layer = layer;
	this->boundSurface = toplevel ? toplevel->surface()
	                   : popup    ? popup->surface()
	                   : layer    ? layer->surface()
	                              : nullptr;

	if (toplevel) {
		QObject::connect(toplevel, &Toplevel::mappedChanged, this, &SandboxSurface::onContentChanged);
		QObject::connect(
		    toplevel,
		    &Toplevel::requestedSizeReleased,
		    this,
		    &SandboxSurface::updateRequestedSize
		);

		QObject::connect(toplevel, &Toplevel::seen, this, [this] {
			if (this->mFill && !this->showing()) this->updateRequestedSize();
		});
	}

	if (popup) {
		QObject::connect(popup, &Popup::mappedChanged, this, &SandboxSurface::onContentChanged);
	}

	if (layer) {
		QObject::connect(layer, &LayerSurface::mappedChanged, this, &SandboxSurface::onContentChanged);

		if (auto* session = this->boundSurface ? this->boundSurface->session() : nullptr) {
			QObject::connect(
			    session,
			    &ClientSession::windowsHiddenChanged,
			    this,
			    &SandboxSurface::onShowingChanged
			);
		}
	}

	// The popups that go with the window go with the item that shows it.
	if (auto* popups = this->popupSet()) {
		QObject::connect(popups, &PopupSet::added, this, &SandboxSurface::onPopupAdded);
	}

	if (auto* surface = this->boundSurface.data()) {
		surface->addViewer(&this->viewer);
		QObject::connect(surface, &Surface::contentChanged, this, &SandboxSurface::onContentChanged);

		QObject::connect(surface, &Surface::frameRequested, this, &SandboxSurface::onFrameRequested);

		// A frame has the pointer looked for again.
		QObject::connect(surface, &Surface::inputRegionChanged, this, &QQuickItem::update);

		this->updateScale();
		this->updateRequestedSize();
		if (this->toplevel && this->showing()) emit this->toplevel->seen();
		if (surface->hasFrameCallbacks()) this->scheduleFrame();
	}

	this->onContentChanged();
	this->updateShown();
	letOthersOpen();
}

namespace {
// The shell's own popup for a popup of a worker. The worker's goes inside as the one item.
const char* const HOST_POPUP = R"(
import QtQuick
import Quickshell._Window
import Quickshell.Sandbox

PopupWindow {
	color: "transparent"
	implicitWidth: Math.max(1, content.implicitWidth)
	implicitHeight: Math.max(1, content.implicitHeight)
	visible: content.mapped

	SandboxSurface {
		id: content
		objectName: "content"
		focus: true
	}
}
)";

Edges::Flags toEdges(uint32_t value) {
	using Anchor = QtWaylandServer::xdg_positioner::anchor;

	switch (value) {
	case Anchor::anchor_top: return Edges::Top;
	case Anchor::anchor_bottom: return Edges::Bottom;
	case Anchor::anchor_left: return Edges::Left;
	case Anchor::anchor_right: return Edges::Right;
	case Anchor::anchor_top_left: return Edges::Top | Edges::Left;
	case Anchor::anchor_bottom_left: return Edges::Bottom | Edges::Left;
	case Anchor::anchor_top_right: return Edges::Top | Edges::Right;
	case Anchor::anchor_bottom_right: return Edges::Bottom | Edges::Right;
	default: return Edges::None;
	}
}

// `shown` is the size of the window the popup goes with, as far as the shell shows it.
void place(ProxyPopupWindow* window, const PopupPlacement& placement, QSize shown) {
	auto* anchor = window->anchor();

	// A popup hangs off its window or a place close by, not off anywhere on the screen.
	const auto reach = limits::MAX_POPUP_OFFSET;
	const auto area =
	    QRect(QPoint(0, 0), shown.expandedTo(QSize(0, 0))).adjusted(-reach, -reach, reach, reach);

	auto rect = placement.anchorRect.translated(placement.offset);
	rect.moveTo(
	    std::clamp(rect.x(), area.left(), area.right()),
	    std::clamp(rect.y(), area.top(), area.bottom())
	);
	rect = rect.intersected(area);

	anchor->setRect(Box(rect.x(), rect.y(), rect.width(), rect.height()));
	anchor->setEdges(toEdges(placement.anchor));
	anchor->setGravity(toEdges(placement.gravity));
	// Moved to be on the screen as a whole, whether or not the worker asks for that: the shell's
	// mark is at its top.
	anchor->setAdjustment(
	    PopupAdjustment::Flags::fromInt(static_cast<int>(placement.adjustment))
	    | PopupAdjustment::Slide
	);
}
} // namespace

PopupSet* SandboxSurface::popupSet() const {
	if (this->toplevel) return this->toplevel->popupSet();
	return this->layer ? this->layer->popupSet() : nullptr;
}

// Of the items that show the window one opens the popup: the one last given input, or any while
// that is not shown. While none is, the popup waits for the first that is.
bool SandboxSurface::hostsPopup(const Popup* popup) const {
	if (popup->hostWindow || popup->isDismissed() || !this->takesInput()) return false;
	const auto* popups = this->popupSet();
	const auto* used = popups ? qobject_cast<SandboxSurface*>(popups->lastUsed) : nullptr;
	return !used || used == this || used->popupSet() != popups || !used->showing();
}

// A popup of the worker's window opened: the shell opens one of its own where the worker
// asked, and shows the worker's in it.
void SandboxSurface::onPopupAdded(Popup* popup) {
	auto* engine = qmlEngine(this);
	if (!engine || !popup) return;

	auto* session = popup->surface() ? popup->surface()->session() : nullptr;

	if (session && session->windowsHidden()) {
		popup->dismiss();
		return;
	}

	if (!this->hostsPopup(popup)) return;

	// Nobody could see it until now, and the press it answers was long ago.
	if (popup->wantsGrab() && !popup->answersPress()) {
		popup->dismiss();
		return;
	}

	// Compiled once for an engine, and kept with its root context for the next popup.
	static const auto name = QStringLiteral("quickshell.sandbox.HostPopup");
	auto* owner = engine->rootContext();
	auto* component = owner->findChild<QQmlComponent*>(name, Qt::FindDirectChildrenOnly);

	if (!component) {
		component = new QQmlComponent(engine, owner);
		component->setObjectName(name);
		component->setData(HOST_POPUP, QUrl(QStringLiteral("qrc:/quickshell/sandbox/HostPopup.qml")));
	}

	auto* window = qobject_cast<ProxyPopupWindow*>(component->create(qmlContext(this)));

	if (!window) {
		qCWarning(logSurface).noquote()
		    << "Could not open a popup for a worker:" << component->errorString();
		popup->dismiss();
		return;
	}

	window->setParent(this);
	popup->hostWindow = window;
	// In an engine that is not a shell's, nothing else brings a window up.
	if (!EngineGeneration::findObjectGeneration(window)) window->reload(nullptr);
	this->hostPopups.append(window);

	// What the item shows of the window the popup goes with.
	const auto shown = [this] {
		auto* surface = this->surface();
		const auto size = surface ? surface->size() : QSize();
		const auto item = QSizeF(this->width(), this->height()).toSize();
		return item.isEmpty() ? size : size.boundedTo(item);
	};

	auto* content = window->findChild<SandboxSurface*>(QStringLiteral("content"));
	window->anchor()->setItem(this);
	place(window, popup->placement(), shown());
	window->bindableGrabFocus().setValue(popup->wantsGrab());

	const auto* screen = this->window() ? this->window()->screen() : qGuiApp->primaryScreen();
	const auto most = QSize(limits::MAX_POPUP_AXIS, limits::MAX_POPUP_AXIS);
	content->setPopup(popup, screen ? most.boundedTo(screen->size()) : most);

	QObject::connect(popup, &Popup::grabChanged, window, [window, popup] {
		window->bindableGrabFocus().setValue(popup->wantsGrab());
	});

	QObject::connect(popup, &Popup::placementChanged, window, [window, popup, shown] {
		place(window, popup->placement(), shown());
	});

	QObject::connect(popup, &Popup::popupDestroyed, window, [this, window] {
		this->hostPopups.removeOne(window);
		window->deleteLater();
	});

	// Closed from outside, as by a click next to it: the worker is told its popup is gone.
	QObject::connect(window, &ProxyWindowBase::visibleChanged, popup, [window, popup] {
		if (!window->isVisible() && popup->isMapped()) popup->dismiss();
	});

	if (session) emit session->popupWindowMade(window);
}

void SandboxSurface::onContentChanged() {
	auto* surface = this->surface();
	const auto mapped = surface && surface->hasContent()
	                 && (this->toplevel ? this->toplevel->isMapped()
	                     : this->popup  ? this->popup->isMapped()
	                                    : this->layer->isMapped());
	auto size = mapped ? surface->size() : QSize(0, 0);

	// The shell's window for a popup is as large as this says, which is no more than a popup
	// may ask for and the screen holds, whatever it then drew.
	if (this->popup) size = size.boundedTo(this->popupBound);

	this->update();

	// Both first: what hears of one can give the item another window.
	const auto sizeChanges = size != this->mSurfaceSize;
	const auto mappedChanges = mapped != this->mMapped;
	this->mSurfaceSize = size;
	this->mMapped = mapped;

	if (sizeChanges) {
		this->setImplicitSize(size.width(), size.height());
		emit this->surfaceSizeChanged();
	}

	if (!mappedChanges || this->mMapped != mapped) return;
	emit this->mappedChanged();
	this->updateShown();
}

void SandboxSurface::updateShown() {
	this->updateKeyboardFocus();

	if (!this->takesInput()) {
		this->cancelPointer();

		const auto windows = this->hostPopups;
		for (auto* window: windows) {
			const auto* content = window->findChild<SandboxSurface*>(QStringLiteral("content"));
			if (content && content->popup) content->popup->dismiss();
		}
	} else if (const auto* popups = this->popupSet()) {
		const auto open = popups->list();

		for (auto* popup: open) {
			this->onPopupAdded(popup);
			// What heard of it can have given the item another window.
			if (this->popupSet() != popups) break;
		}
	}
}

void SandboxSurface::setFill(bool fill) {
	if (fill == this->mFill) return;
	this->mFill = fill;
	this->updateRequestedSize();
	emit this->fillChanged();
}

void SandboxSurface::setFocusOnPress(bool focusOnPress) {
	if (focusOnPress == this->mFocusOnPress) return;
	this->mFocusOnPress = focusOnPress;
	emit this->focusOnPressChanged();
}

void SandboxSurface::updateRequestedSize() {
	// A layer surface is as large as the shell's window for it, once that window has the
	// size the shell's own compositor gave it.
	if (this->layer) {
		auto* window = this->window();
		const auto size = QSize(qRound(this->width()), qRound(this->height()));
		if (window && window->isExposed() && !size.isEmpty()) this->layer->configure(size);
		return;
	}

	if (!this->toplevel) return;

	if (this->mFill) {
		// Out of sight it has no say over one that is seen.
		if (!this->showing()) {
			if (this->toplevel->isSizedByOther(this)) return;
			const auto* surface = this->surface();

			if (surface && surface->isSeenBesides(&this->viewer)) {
				this->toplevel->releaseRequestedSize(this);
				return;
			}
		}

		const auto size = QSize(qRound(this->width()), qRound(this->height()));
		this->toplevel->setRequestedSize(this, size);
	} else {
		this->toplevel->releaseRequestedSize(this);
	}
}

void SandboxSurface::updateScale() {
	auto* surface = this->surface();
	if (!surface) return;

	const auto* window = this->window();
	auto* screen = window ? window->screen() : nullptr;
	// One that named a screen is on that. Without, the shell's compositor chose.
	if (this->layer && this->layer->screen()) screen = this->layer->screen();
	this->viewer.screen = screen;
	this->viewer.scale = window ? window->effectiveDevicePixelRatio() : qGuiApp->devicePixelRatio();
	this->viewer.showing = this->showing();
	surface->viewersChanged();
}

void SandboxSurface::updateKeyboardFocus() {
	auto* surface = this->surface();
	if (!surface) return;

	if (!this->hasActiveFocus() || !this->takesInput()) {
		this->leaveKeyboard();
		return;
	}

	this->gaveKeyboard = true;
	if (auto* popups = this->popupSet()) popups->lastUsed = this;
	seat()->keyboardEnter(surface);
	if (this->toplevel) this->toplevel->setActivated(true);
}

void SandboxSurface::leaveKeyboard() {
	if (!this->gaveKeyboard) return;
	this->gaveKeyboard = false;
	seat()->keyboardLeave(this->boundSurface);
	if (this->toplevel) this->toplevel->setActivated(false);
}

void SandboxSurface::enterPointer(const QPointF& position) {
	this->gavePointer = true;
	if (auto* popups = this->popupSet()) popups->lastUsed = this;
	seat()->pointerEnter(this->boundSurface, position);
}

void SandboxSurface::leavePointer() {
	if (!this->gavePointer) return;
	this->gavePointer = false;
	seat()->pointerLeave(this->boundSurface);
}

void SandboxSurface::watchWindow(QQuickWindow* window) {
	if (window == this->watchedWindow) return;

	if (this->watchedWindow) {
		QObject::disconnect(this->watchedWindow, nullptr, this, nullptr);
		this->watchedWindow->removeEventFilter(this);
	}

	this->watchedWindow = window;
	if (!window) return;
	window->installEventFilter(this);

	QObject::connect(window, &QQuickWindow::frameSwapped, this, &SandboxSurface::onFrameSwapped);

	QObject::connect(window, &QWindow::visibleChanged, this, &SandboxSurface::onShowingChanged);
	QObject::connect(window, &QWindow::screenChanged, this, &SandboxSurface::updateScale);
}

// The window is on screen, or changed size there: what a layer surface is told.
bool SandboxSurface::eventFilter(QObject* watched, QEvent* event) {
	const auto shown = event->type() == QEvent::Expose || event->type() == QEvent::Resize;

	if (shown && this->layer && watched == this->watchedWindow) {
		QMetaObject::invokeMethod(this, &SandboxSurface::updateRequestedSize, Qt::QueuedConnection);
	}

	return this->QQuickItem::eventFilter(watched, event);
}

void SandboxSurface::onShowingChanged() {
	auto* surface = this->surface();
	if (!surface) return;
	if (surface->hasFrameCallbacks()) this->scheduleFrame();
	this->updateScale();

	if (this->toplevel && this->mFill) {
		if (!this->showing()) this->toplevel->offerRequestedSize(this);
		this->updateRequestedSize();
	}

	if (this->toplevel && this->showing()) emit this->toplevel->seen();
	this->updateShown();
}

void SandboxSurface::onFrameRequested() { this->scheduleFrame(); }

// The worker hears that its frame was shown once the shell has drawn a frame of its own with
// it. While the item is not shown that does not happen, and the worker stops drawing.
void SandboxSurface::scheduleFrame() {
	if (!this->showing()) return;
	this->update();
}

void SandboxSurface::onFrameSwapped() {
	auto* surface = this->surface();
	if (!surface) return;

	if (this->showing()) surface->sendFrameDone();

	// Nothing says when something around the item moved it, as scrolling does. A frame that
	// drew it off the grid is followed by one that does not.
	if (this->mMapped) {
		const auto moved = this->offsetToPixelGrid() - this->pixelOffset;
		if (qAbs(moved.x()) > 0.01 || qAbs(moved.y()) > 0.01) this->update();
	}
}

// The scene took up new content. No frame from here on samples the buffers before it, and the
// frames before have been rendered.
void SandboxSurface::onContentSynced() {
	if (auto* surface = this->surface()) surface->releaseRetired();
}

void SandboxSurface::itemChange(ItemChange change, const ItemChangeData& data) {
	if (change == ItemSceneChange) {
		this->watchWindow(data.window);
		this->onShowingChanged();
	} else if (change == ItemDevicePixelRatioHasChanged) {
		this->updateScale();
	} else if (change == ItemVisibleHasChanged) {
		this->onShowingChanged();
	}

	this->QQuickItem::itemChange(change, data);
}

void SandboxSurface::geometryChange(const QRectF& newGeometry, const QRectF& oldGeometry) {
	this->QQuickItem::geometryChange(newGeometry, oldGeometry);
	const auto follows = this->mFill || this->layer;
	if (follows && newGeometry.size() != oldGeometry.size()) this->updateRequestedSize();
}

namespace {

// What one SandboxSurface draws: an image node, and the textures behind it, which live and
// die on the render thread with the node.
class SurfaceNode: public QSGNode {
public:
	explicit SurfaceNode(QQuickWindow* window): image(window->createImageNode()) {
		this->image->setOwnsTexture(false);
		this->appendChildNode(this->image);
	}

	QSGImageNode* image;
	std::unique_ptr<QSGTexture> copied;
	quint64 serial = ~0ULL;

#ifdef QS_SANDBOX_DMABUF
	struct Import {
		std::weak_ptr<DmabufContents> contents;
		std::unique_ptr<qs::wayland::buffer::WlBufferQSGTexture> texture;
	};

	// A worker cycles through a few buffers; each is imported once.
	std::vector<Import> imports;

	QSGTexture* import(const std::shared_ptr<DmabufContents>& contents, QQuickWindow* window) {
		std::erase_if(this->imports, [](const Import& entry) { return entry.contents.expired(); });

		for (const auto& entry: this->imports) {
			if (entry.contents.lock() == contents) return entry.texture->texture();
		}

		using qs::wayland::buffer::WlBuffer;
		using qs::wayland::buffer::WlBufferManager;

		auto wrapped = std::unique_ptr<WlBuffer>(
		    WlBufferManager::wrapForeignDmabuf(contents->attributes, contents->hasAlpha)
		);

		if (!wrapped) return nullptr;

		auto texture =
		    std::unique_ptr<qs::wayland::buffer::WlBufferQSGTexture>(wrapped->createQsgTexture(window));

		if (!texture || !texture->texture()) return nullptr;

		auto* result = texture->texture();
		this->imports.push_back({.contents = contents, .texture = std::move(texture)});
		return result;
	}
#endif
};

} // namespace

QSGNode* SandboxSurface::updatePaintNode(QSGNode* oldNode, UpdatePaintNodeData* /*data*/) {
	auto* surface = this->surface();

	if (!surface || !this->mMapped) {
		this->viewer.serial = 0;
		if (oldNode) {
			QMetaObject::invokeMethod(this, &SandboxSurface::onContentSynced, Qt::QueuedConnection);
		}
		delete oldNode;
		return nullptr;
	}

	auto* node = static_cast<SurfaceNode*>(oldNode); // NOLINT
	if (!node) node = new SurfaceNode(this->window());

	const auto bufferSize = surface->bufferSize();

	if (node->serial != surface->serial()) {
		node->serial = surface->serial();
		this->viewer.serial = node->serial;
		QMetaObject::invokeMethod(this, &SandboxSurface::onContentSynced, Qt::QueuedConnection);
		QSGTexture* texture = nullptr;

#ifdef QS_SANDBOX_DMABUF
		if (const auto& dmabuf = surface->dmabuf()) {
			texture = node->import(dmabuf, this->window());

			if (!texture) {
				// The worker handed over something the GPU driver will not take.
				QMetaObject::invokeMethod(this, &SandboxSurface::onImportFailed, Qt::QueuedConnection);
				this->viewer.serial = 0;
				delete node;
				return nullptr;
			}

			node->copied.reset();
		}
#endif

		if (!texture) {
			const auto& image = surface->image();

			const auto options = image.hasAlphaChannel() ? QQuickWindow::TextureHasAlphaChannel
			                                             : QQuickWindow::CreateTextureOptions();

			node->copied.reset(this->window()->createTextureFromImage(image, options));
			texture = node->copied.get();
		}

		node->image->setTexture(texture);
		node->image->setSourceRect(QRectF(QPointF(0, 0), bufferSize));
	}

	// A layout can put the item between two pixels, where every pixel of the worker's would be
	// a mix of two. The content is moved onto the grid, which it was drawn for.
	this->pixelOffset = this->offsetToPixelGrid();
	const auto size = surface->size();
	node->image->setRect(QRectF(this->pixelOffset, QSizeF(size)));
	node->image->setFiltering(QSGTexture::Linear);
	return node;
}

QPointF SandboxSurface::offsetToPixelGrid() const {
	const auto scale = this->window() ? this->window()->effectiveDevicePixelRatio() : 1.0;
	const auto origin = this->mapToScene(QPointF(0, 0)) * scale;
	return QPointF(std::round(origin.x()) - origin.x(), std::round(origin.y()) - origin.y()) / scale;
}

void SandboxSurface::onImportFailed() {
	// A popup or a window of the worker's own is shown without a session set on this item.
	auto* owner = this->session.data();
	if (!owner) {
		if (auto* surface = this->surface())
			owner = ClientSession::fromClient(surface->resource()->client());
	}

	if (owner) owner->kick("the renderer refused a buffer");
}

bool SandboxSurface::contains(const QPointF& point) const {
	if (!this->QQuickItem::contains(point)) return false;

	auto* surface = this->surface();
	// What is under it takes the input while there is nothing to see.
	if (!surface || !this->mMapped) return false;

	const auto* region = surface->inputRegion();
	return !region || region->contains(QPoint(qFloor(point.x()), qFloor(point.y())));
}

void SandboxSurface::hoverEnterEvent(QHoverEvent* event) {
	auto* surface = this->surface();
	if (surface) this->enterPointer(event->position());
	event->setAccepted(surface != nullptr);
}

void SandboxSurface::hoverMoveEvent(QHoverEvent* event) {
	auto* surface = this->surface();

	if (surface) {
		this->enterPointer(event->position());
		seat()->pointerMotion(surface, event->position());
	}

	event->setAccepted(surface != nullptr);
}

void SandboxSurface::hoverLeaveEvent(QHoverEvent* event) {
	auto* surface = this->surface();
	if (surface && this->pressedButtons == Qt::NoButton) this->leavePointer();
	event->setAccepted(surface != nullptr);
}

void SandboxSurface::mousePressEvent(QMouseEvent* event) {
	auto* surface = this->surface();

	if (!surface || !this->mMapped) {
		event->ignore();
		return;
	}

	if (this->mFocusOnPress) {
		this->forceActiveFocus(Qt::MouseFocusReason);

		// What hears of that can hide the item or give it another window, which was not pressed.
		if (this->surface() != surface || !this->takesInput()) {
			event->accept();
			return;
		}
	}

	this->enterPointer(event->position());
	seat()->pointerMotion(surface, event->position());
	seat()->pointerButton(surface, event->button(), true);
	this->pressedButtons |= event->button();
	event->accept();
}

void SandboxSurface::mouseMoveEvent(QMouseEvent* event) {
	auto* surface = this->surface();
	if (surface) seat()->pointerMotion(surface, event->position());
	event->setAccepted(surface != nullptr);
}

void SandboxSurface::mouseReleaseEvent(QMouseEvent* event) {
	auto* surface = this->surface();

	if (!surface) {
		this->pressedButtons = Qt::NoButton;
		event->ignore();
		return;
	}

	seat()->pointerMotion(surface, event->position());

	if (this->pressedButtons.testFlag(event->button())) {
		seat()->pointerButton(surface, event->button(), false);
		this->pressedButtons &= ~Qt::MouseButtons(event->button());
	}

	// A finger is nowhere once it is lifted.
	const auto lifted = event->deviceType() == QInputDevice::DeviceType::TouchScreen;

	if (this->pressedButtons == Qt::NoButton && (lifted || !this->contains(event->position()))) {
		this->leavePointer();
	}

	event->accept();
}

void SandboxSurface::mouseUngrabEvent() {
	if (this->pressedButtons != Qt::NoButton) this->cancelPointer();
	this->QQuickItem::mouseUngrabEvent();
}

// Something else took what was pressed, or there is nothing to press any more. Letting go of the
// buttons would make it a click.
void SandboxSurface::cancelPointer() {
	this->pressedButtons = Qt::NoButton;
	this->leavePointer();
}

void SandboxSurface::wheelEvent(QWheelEvent* event) {
	auto* surface = this->surface();

	if (!surface || !this->mMapped) {
		event->ignore();
		return;
	}

	this->enterPointer(event->position());

	seat()->pointerAxis(
	    surface,
	    event->angleDelta(),
	    event->pixelDelta(),
	    event->phase() != Qt::NoScrollPhase,
	    event->phase() == Qt::ScrollEnd
	);

	event->accept();
}

void SandboxSurface::keyPressEvent(QKeyEvent* event) {
	auto* surface = this->surface();
	const auto code = surface && this->takesInput() ? keyCode(event) : 0;

	if (code == 0) {
		event->ignore();
		return;
	}

	// The worker repeats held keys itself.
	if (!event->isAutoRepeat()) seat()->keyboardKey(surface, code, true, isPaste(event));
	event->accept();
}

void SandboxSurface::keyReleaseEvent(QKeyEvent* event) {
	auto* surface = this->surface();
	const auto code = surface && this->takesInput() ? keyCode(event) : 0;

	if (code == 0) {
		event->ignore();
		return;
	}

	if (!event->isAutoRepeat()) seat()->keyboardKey(surface, code, false);
	event->accept();
}

void SandboxSurface::focusInEvent(QFocusEvent* event) {
	this->QQuickItem::focusInEvent(event);
	this->updateKeyboardFocus();
}

void SandboxSurface::focusOutEvent(QFocusEvent* event) {
	this->QQuickItem::focusOutEvent(event);
	this->updateKeyboardFocus();
}

} // namespace qs::sandbox
