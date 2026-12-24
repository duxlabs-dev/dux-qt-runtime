#include "layerhost.hpp"
#include <algorithm>
#include <cstdint>
#include <utility>

#include <qcontainerfwd.h>
#include <qguiapplication.h>
#include <qlist.h>
#include <qlogging.h>
#include <qloggingcategory.h>
#include <qmargins.h>
#include <qobject.h>
#include <qobjectdefs.h>
#include <qpointer.h>
#include <qqml.h>
#include <qqmlcomponent.h>
#include <qqmlcontext.h>
#include <qqmlengine.h>
#include <qqmllist.h>
#include <qquickitem.h>
#include <qrect.h>
#include <qregion.h>
#include <qscreen.h>
#include <qsize.h>
#include <qstring.h>
#include <qurl.h>
#include <qvariant.h>
#include <qwayland-server-wlr-layer-shell-unstable-v1.h>

#include "../core/generation.hpp"
#include "../core/logcat.hpp"
#include "../core/qmlglobal.hpp"
#include "../core/region.hpp"
#include "../core/reload.hpp"
#include "../core/types.hpp"
#include "../window/panelinterface.hpp"
#include "../window/popupwindow.hpp"
#include "../window/proxywindow.hpp"
#include "compositor.hpp"
#include "layershell.hpp"
#include "surface.hpp"
#include "surfaceitem.hpp"
#include "xdgshell.hpp"

namespace qs::sandbox {

namespace {
QS_LOGGING_CATEGORY(logLayers, "quickshell.sandbox.layers", QtWarningMsg);

// The shell's own window for a layer surface of a worker. The worker's goes inside as the
// one item, and decides nothing but what is set on this from its requests.
const char* const HOST_LAYER = R"(
import QtQuick
import Quickshell.Wayland
import Quickshell.Sandbox

WlrLayershell {
	color: "transparent"

	SandboxSurface {
		objectName: "content"
		anchors.fill: parent
		focus: true
	}
}
)";

// The shell's own window for one a worker means to stand among the user's windows. The
// worker's is as large as this one is, once this one is shown.
const char* const HOST_FLOATING = R"(
import QtQuick
import Quickshell._Window
import Quickshell.Sandbox

FloatingWindow {
	color: "transparent"

	SandboxSurface {
		objectName: "content"
		anchors.fill: parent
		fill: true
		focus: true
	}
}
)";

// What the worker asked for, as properties of the shell's window. The worker's enumerations
// for the layer and the keyboard are the window's own.
QVariantMap windowProperties(const LayerState& state) {
	using Anchor = QtWaylandServer::zwlr_layer_surface_v1::anchor;

	Anchors anchors;
	anchors.mLeft = (state.anchor & Anchor::anchor_left) != 0;
	anchors.mRight = (state.anchor & Anchor::anchor_right) != 0;
	anchors.mTop = (state.anchor & Anchor::anchor_top) != 0;
	anchors.mBottom = (state.anchor & Anchor::anchor_bottom) != 0;

	Margins margins;
	margins.left = state.margins.left();
	margins.right = state.margins.right();
	margins.top = state.margins.top();
	margins.bottom = state.margins.bottom();

	QVariantMap properties = {
	    {"anchors", QVariant::fromValue(anchors)},
	    {"margins", QVariant::fromValue(margins)},
	    {"layer", static_cast<int>(state.layer)},
	    {"keyboardFocus", static_cast<int>(state.keyboard)},
	    {"implicitWidth", std::max(1, state.size.width())},
	    {"implicitHeight", std::max(1, state.size.height())},
	};

	// Setting a zone sets the mode that goes by it. Below zero the window ignores the zones
	// of others, and has none.
	if (state.exclusiveZone < 0) {
		properties.insert("exclusionMode", QVariant::fromValue(ExclusionMode::Ignore));
	} else {
		properties.insert("exclusiveZone", state.exclusiveZone);
	}

	return properties;
}

// The part of the window that takes input is the part of the worker's surface that does.
void applyInputRegion(ProxyWindowBase* window, const QRegion* region) {
	auto* before = window->mask();

	if (!region) {
		window->setMask(nullptr);
		delete before;
		return;
	}

	auto* mask = new PendingRegion(window);
	auto parts = mask->regions();

	for (const auto& rect: *region) {
		auto* part = new PendingRegion(mask);
		part->setProperty("x", rect.x());
		part->setProperty("y", rect.y());
		part->setProperty("width", rect.width());
		part->setProperty("height", rect.height());
		parts.append(&parts, part);
	}

	window->setMask(mask);
	delete before;
}

// One part in this many of a screen is the most a worker's windows keep free for themselves,
// and what the panels of others are taken to at most.
constexpr int PANEL_SHARE = 4;

// The size of the screen the window is on. If the compositor picks one, of the smallest.
QSize screenSize(const QScreen* screen) {
	if (screen) return screen->size();

	auto size = QSize(limits::MAX_BUFFER_AXIS, limits::MAX_BUFFER_AXIS);
	for (const auto* any: QGuiApplication::screens()) size = size.boundedTo(any->size());
	return size;
}

// The bounds the worker set for the size of a floating window, as properties of the shell's.
QVariantMap sizeBounds(const Toplevel* toplevel) {
	const auto most = toplevel->maximumSize();
	const auto bound = [](int length) { return length == 0 ? limits::MAX_BUFFER_AXIS : length; };

	return {
	    {"minimumSize", toplevel->minimumSize().boundedTo(screenSize(nullptr))},
	    {"maximumSize", QSize(bound(most.width()), bound(most.height()))},
	};
}

// Bounds the margins to what keeps all of the window in `room`. One only counts on a side
// the window is anchored to, and between two the window is as large as they leave it.
void boundMargins(LayerState& state, QSize room) {
	using Anchor = QtWaylandServer::zwlr_layer_surface_v1::anchor;

	const auto bounded =
	    [&](int& start, int& end, uint32_t startAnchor, uint32_t endAnchor, int left) {
		    const auto atStart = (state.anchor & startAnchor) != 0;
		    const auto atEnd = (state.anchor & endAnchor) != 0;
		    start = atStart ? std::clamp(start, 0, std::max(0, left)) : 0;
		    end = atEnd ? std::clamp(end, 0, std::max(0, left - start)) : 0;
	    };

	auto left = state.margins.left();
	auto right = state.margins.right();
	auto top = state.margins.top();
	auto bottom = state.margins.bottom();
	const auto spare = room - state.size.expandedTo(QSize(1, 1));
	bounded(left, right, Anchor::anchor_left, Anchor::anchor_right, spare.width());
	bounded(top, bottom, Anchor::anchor_top, Anchor::anchor_bottom, spare.height());
	state.margins = QMargins(left, top, right, bottom);
}

// Bounds the zone the window keeps others out of to `most` on its axis, the margin next to it
// included, and returns what it takes of the screen.
QSize boundZone(LayerState& state, QSize most) {
	using Anchor = QtWaylandServer::zwlr_layer_surface_v1::anchor;

	if (state.exclusiveZone <= 0) return QSize(0, 0);
	const auto has = [&](uint32_t anchor) { return (state.anchor & anchor) != 0; };
	const auto across = has(Anchor::anchor_left) != has(Anchor::anchor_right);
	const auto along = has(Anchor::anchor_top) != has(Anchor::anchor_bottom);

	// In a corner, or held to no one edge, it has no zone.
	if (across == along) {
		state.exclusiveZone = 0;
		return QSize(0, 0);
	}

	const auto& margins = state.margins;
	// The other of the two is zero.
	const auto margin = along ? margins.top() + margins.bottom() : margins.left() + margins.right();
	const auto free = (along ? most.height() : most.width()) - margin;
	state.exclusiveZone = std::clamp(state.exclusiveZone, 0, std::max(0, free));
	if (state.exclusiveZone == 0) return QSize(0, 0);

	const auto taken = state.exclusiveZone + margin;
	return along ? QSize(0, taken) : QSize(taken, 0);
}
} // namespace

LayerHost::LayerHost(ClientSession* session, QObject* owner, QQmlComponent* mark)
    : QObject(session)
    , session(session)
    , owner(owner)
    , mark(mark) {
	QObject::connect(session, &ClientSession::layerSurfaceReady, this, &LayerHost::onLayerReady);
	QObject::connect(session, &ClientSession::toplevelsChanged, this, &LayerHost::onToplevelsChanged);
	QObject::connect(session, &ClientSession::popupWindowMade, this, &LayerHost::onPopupWindowMade);
	QObject::connect(session, &ClientSession::windowsHiddenChanged, this, &LayerHost::refresh);

	const auto watchScreen = [this](QScreen* screen) {
		QObject::connect(screen, &QScreen::geometryChanged, this, &LayerHost::refresh);
	};

	for (auto* screen: QGuiApplication::screens()) watchScreen(screen);
	QObject::connect(qGuiApp, &QGuiApplication::screenAdded, this, watchScreen);
	QObject::connect(qGuiApp, &QGuiApplication::screenAdded, this, &LayerHost::refresh);
}

LayerHost::~LayerHost() {
	// Before the worker's surfaces go, which the windows show.
	for (auto* window: std::as_const(this->windows)) delete window;
	for (auto* window: std::as_const(this->floating)) delete window;
}

QObject* LayerHost::create(const char* source, const QVariantMap& properties) {
	auto* engine = this->owner ? qmlEngine(this->owner) : nullptr;
	if (!engine) return nullptr;

	auto component = QQmlComponent(engine);
	component.setData(source, QUrl(QStringLiteral("qrc:/quickshell/sandbox/HostWindow.qml")));
	auto* made = component.createWithInitialProperties(properties, qmlContext(this->owner));

	if (!made || !made->findChild<SandboxSurface*>(QStringLiteral("content"))) {
		qCWarning(logLayers).noquote()
		    << "Could not open a window for a worker:" << component.errorString();
		delete made;
		return nullptr;
	}

	made->setParent(this);

	// In an engine that is not a shell's, nothing else brings a window up.
	if (!EngineGeneration::findObjectGeneration(made)) {
		if (auto* reloadable = qobject_cast<Reloadable*>(made)) reloadable->reload(nullptr);
	}

	return made;
}

// The mark is at the top centre of a window, and a worker must not get it off the screen while
// the rest of the window shows. So neither a size nor a margin reaches past the screen, and
// the zones the worker's windows keep free, which move its other windows, are small and are
// taken off the room for margins. Zones of other programs still move a window that is not
// held at the top: one that reaches nearly as far up as the screen can lose its top to them
// but never its bottom, so it is marked there too.
void LayerHost::place() {
	struct Entry {
		LayerSurface* layer;
		Placement placement;
		QSize screen;
		// What of the screen its zone takes.
		QSize taken;
	};

	QList<Entry> entries;

	const auto takenByOthers = [&](const LayerSurface* layer) {
		auto taken = QSize(0, 0);

		for (const auto& other: entries) {
			const auto apart =
			    layer->screen() && other.layer->screen() && layer->screen() != other.layer->screen();
			if (other.layer != layer && !apart) taken += other.taken;
		}

		return taken;
	};

	// In the order they were made, so an earlier window's zone does not give way to a later one's.
	for (auto* layer: this->session->layers()) {
		if (!this->windows.contains(layer)) continue;

		const auto screen = screenSize(layer->screen());
		auto state = layer->state();
		if (this->session->windowsHidden()) state.keyboard = {};
		state.size = state.size.boundedTo(screen);
		boundMargins(state, screen);

		const auto taken = boundZone(state, screen / PANEL_SHARE - takenByOthers(layer));
		entries.append(
		    {.layer = layer, .placement = {.state = state}, .screen = screen, .taken = taken}
		);
	}

	this->placements.clear();

	for (auto& [layer, placement, screen, taken]: entries) {
		auto& state = placement.state;

		// Below zero it is not moved by the zones of others.
		if (state.exclusiveZone >= 0) {
			const auto room = screen - takenByOthers(layer);
			boundMargins(state, room);

			const auto reach = state.size.height() + state.margins.bottom();
			const auto fromTop = (state.anchor & QtWaylandServer::zwlr_layer_surface_v1::anchor_top) != 0;
			placement.atBottom = !fromTop && reach > room.height() - screen.height() / PANEL_SHARE;
		}

		this->placements.insert(layer, placement);
	}
}

void LayerHost::refresh() {
	if (!this->session) return;
	this->place();

	for (const auto& [layer, window]: this->windows.asKeyValueRange()) {
		if (!window) continue;

		const auto properties = windowProperties(this->placements.value(layer).state);
		for (const auto& [name, value]: properties.asKeyValueRange()) {
			window->setProperty(name.toUtf8().constData(), value);
		}

		this->show(layer, window);
	}

	this->refreshMarks();
}

// The window stays on the screen while it is hidden, for its place among the others and so
// that the worker is not told it was closed.
void LayerHost::show(LayerSurface* layer, QObject* window) {
	auto* proxy = ProxyWindowBase::forObject(window);
	if (!proxy || !this->session) return;

	static const auto nowhere = QRegion();
	const auto hidden = this->session->windowsHidden();
	auto* surface = layer->surface();
	proxy->contentItem()->setOpacity(hidden ? 0 : 1);
	applyInputRegion(proxy, hidden ? &nowhere : surface ? surface->inputRegion() : nullptr);
}

// Of all the worker does, what reaches the mark on one of its windows.
QVariantMap LayerHost::markProperties(QObject* window) const {
	using Layer = QtWaylandServer::zwlr_layer_surface_v1;

	// Any of the worker's windows can show what the user types into another of them. A floating
	// one gets the keyboard like the windows it stands among.
	const auto asks = std::ranges::any_of(this->windows.keys(), [](const LayerSurface* layer) {
		return layer->state().keyboard != Layer::keyboard_interactivity_none;
	});
	const auto keyboard = asks || !this->floating.isEmpty();

	auto atBottom = this->placements.value(this->windows.key(window, nullptr)).atBottom;

	// The compositor may keep a popup clear of panels, and one this high does not fit there.
	if (const auto* popup = qobject_cast<ProxyPopupWindow*>(window)) {
		const auto screen = screenSize(popup->qscreen()).height();
		atBottom = popup->height() > screen - screen / PANEL_SHARE;
	}

	return {
	    {"keyboard", keyboard},
	    {"atBottom", atBottom},
	    {"window", QVariant::fromValue(window)},
	};
}

void LayerHost::refreshMarks() {
	this->marks.removeIf([](const QPointer<QQuickItem>& mark) { return mark.isNull(); });

	for (const auto& mark: std::as_const(this->marks)) {
		const auto properties = this->markProperties(mark->parent());

		for (const auto& [name, value]: properties.asKeyValueRange()) {
			const auto key = name.toUtf8();
			if (mark->metaObject()->indexOfProperty(key) != -1) mark->setProperty(key, value);
		}
	}
}

// Puts the shell's own mark on its window for one of the worker's.
void LayerHost::addMark(QObject* window) {
	auto* proxy = ProxyWindowBase::forObject(window);
	if (!this->mark || !proxy) return;

	// Where it was declared, which is the only place a bound component can be made.
	auto* context = this->mark->creationContext();
	auto* made = this->mark->beginCreate(context ? context : qmlContext(window));
	auto* item = qobject_cast<QQuickItem*>(made);

	if (item) {
		item->setParent(window);
		item->setParentItem(proxy->contentItem());

		// Set before the instance is complete, for one that requires them.
		auto properties = this->markProperties(window);
		properties.removeIf([&](const auto& property) {
			return item->metaObject()->indexOfProperty(property.key().toUtf8()) == -1;
		});

		this->mark->setInitialProperties(item, properties);
	}

	if (made) this->mark->completeCreate();

	if (!item || this->mark->isError()) {
		qCWarning(logLayers).noquote()
		    << "Could not put the mark on a worker's window:"
		    << (made && !item ? QStringLiteral("it is not an Item") : this->mark->errorString());
		delete made;
		return;
	}

	// Over the worker's surface, whatever the component says of it.
	item->setZ(1000000);
	this->marks.append(item);
}

void LayerHost::onPopupWindowMade(QObject* window) {
	this->addMark(window);

	if (auto* popup = qobject_cast<ProxyWindowBase*>(window)) {
		QObject::connect(popup, &ProxyWindowBase::heightChanged, this, &LayerHost::refreshMarks);
	}
}

// A worker may have the same few windows, of either kind.
bool LayerHost::hasRoom() const {
	return this->windows.size() + this->floating.size() < limits::MAX_LAYER_SURFACES;
}

void LayerHost::onLayerReady(LayerSurface* layer) {
	if (!layer || layer->isClosed() || this->windows.contains(layer)) return;

	if (!this->hasRoom()) {
		layer->close();
		return;
	}

	// The marks on the other windows hear of it before it shows.
	this->windows.insert(layer, nullptr);
	this->refresh();

	auto properties = windowProperties(this->placements.value(layer).state);
	properties.insert("namespace", layer->ns());

	if (auto* screen = layer->screen()) {
		auto* tracked = QuickshellTracked::instance();
		auto* info = tracked ? tracked->screenInfo(screen) : nullptr;
		if (info) properties.insert("screen", QVariant::fromValue(info));
	}

	auto* window = qobject_cast<ProxyWindowBase*>(this->create(HOST_LAYER, properties));

	if (!window) {
		this->windows.remove(layer);
		this->refresh();
		layer->close();
		return;
	}

	auto* content = window->findChild<SandboxSurface*>(QStringLiteral("content"));
	this->windows.insert(layer, window);
	content->setLayerSurface(layer);
	this->show(layer, window);

	QObject::connect(layer, &LayerSurface::stateChanged, this, &LayerHost::refresh);
	this->addMark(window);

	// The surface outlives its role: it can say this after the layer surface is gone, while
	// the window is still on its way out.
	if (auto* surface = layer->surface()) {
		const QPointer<LayerSurface> guard = layer;
		QObject::connect(surface, &Surface::inputRegionChanged, window, [this, window, guard] {
			if (guard) this->show(guard, window);
		});
	}

	// Taking its buffer away takes the window off the screen. So does anything that ends it.
	QObject::connect(layer, &LayerSurface::mappedChanged, this, [this, layer] {
		if (!layer->isMapped()) this->drop(layer);
	});

	QObject::connect(layer, &LayerSurface::layerClosed, this, [this, layer] { this->drop(layer); });

	QObject::connect(layer, &LayerSurface::layerSurfaceDestroyed, this, [this, layer] {
		this->drop(layer);
	});

	// Closed from outside, as by the screen going away: the worker is told its window is gone.
	QObject::connect(window, &ProxyWindowBase::visibleChanged, layer, [window, layer] {
		if (!window->isVisible()) layer->close();
	});
}

// A worker's windows are watched from when they are made. Which of them stand among the
// user's own is known when they first show.
void LayerHost::onToplevelsChanged() {
	if (!this->session) return;

	for (auto* toplevel: this->session->toplevels()) {
		if (this->watched.contains(toplevel)) continue;
		this->watched.insert(toplevel);

		QObject::connect(toplevel, &Toplevel::mappedChanged, this, [this, toplevel] {
			this->onToplevelMapped(toplevel);
		});

		QObject::connect(toplevel, &Toplevel::toplevelDestroyed, this, [this, toplevel] {
			this->dropFloating(toplevel);
			this->watched.remove(toplevel);
			this->dismissed.remove(toplevel);
		});

		if (toplevel->isMapped()) this->onToplevelMapped(toplevel);
	}
}

void LayerHost::onToplevelMapped(Toplevel* toplevel) {
	if (!toplevel->isMapped()) {
		this->dropFloating(toplevel);
		this->dismissed.remove(toplevel);
		return;
	}

	auto* surface = toplevel->surface();
	const auto known = this->floating.contains(toplevel) || this->dismissed.contains(toplevel);
	if (!toplevel->isFloating() || known || !surface) return;

	if (!this->hasRoom()) {
		this->dismissed.insert(toplevel);
		toplevel->sendClose();
		return;
	}

	if (!this->session || !this->session->countCommit(limits::COMMITS_PER_WINDOW)) return;

	// No larger than a screen, or the mark at its top could be off it.
	const auto screen = screenSize(nullptr);
	const auto size = surface->size().boundedTo(screen);

	QVariantMap properties = {
	    {"title", toplevel->title()},
	    {"implicitWidth", size.width()},
	    {"implicitHeight", size.height()},
	};

	properties.insert(sizeBounds(toplevel));
	auto* window = this->create(HOST_FLOATING, properties);

	if (!window) {
		this->dismissed.insert(toplevel);
		toplevel->sendClose();
		return;
	}

	this->floating.insert(toplevel, window);
	this->addMark(window);
	this->refreshMarks();
	window->findChild<SandboxSurface*>(QStringLiteral("content"))->setToplevel(toplevel);

	QObject::connect(toplevel, &Toplevel::titleChanged, window, [window, toplevel] {
		window->setProperty("title", toplevel->title());
	});

	QObject::connect(toplevel, &Toplevel::sizeBoundsChanged, window, [window, toplevel] {
		const auto bounds = sizeBounds(toplevel);
		for (const auto& [name, value]: bounds.asKeyValueRange()) {
			window->setProperty(name.toUtf8().constData(), value);
		}
	});

	// Closed by the user: the worker is asked to close its own, and this one is gone either way.
	QObject::connect(window, SIGNAL(visibleChanged()), this, SLOT(onHostWindowHidden()));
}

void LayerHost::onHostWindowHidden() {
	auto* window = this->sender();
	if (!window || window->property("visible").toBool()) return;

	auto* toplevel = this->floating.key(window, nullptr);
	if (!toplevel) return;

	this->dismissed.insert(toplevel);
	toplevel->sendClose();
	this->dropFloating(toplevel);
}

void LayerHost::dropFloating(Toplevel* toplevel) {
	auto* window = this->floating.take(toplevel);
	if (!window) return;
	this->refreshMarks();

	QObject::disconnect(toplevel, nullptr, window, nullptr);
	QObject::disconnect(window, nullptr, this, nullptr);
	window->deleteLater();
}

void LayerHost::drop(LayerSurface* layer) {
	auto* window = this->windows.take(layer);
	if (!window) return;
	this->refresh();

	// Shown again, it is watched again.
	QObject::disconnect(layer, nullptr, this, nullptr);
	QObject::disconnect(layer, nullptr, window, nullptr);
	QObject::disconnect(window, nullptr, layer, nullptr);
	if (auto* surface = layer->surface()) QObject::disconnect(surface, nullptr, window, nullptr);
	window->deleteLater();
}

} // namespace qs::sandbox
