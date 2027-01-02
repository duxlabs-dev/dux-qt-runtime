#include "xdgshell.hpp"
#include <algorithm>
#include <cstdint>

#include <qbytearray.h>
#include <qlatin1stringview.h>
#include <qobject.h>
#include <qpoint.h>
#include <qrect.h>
#include <qsize.h>
#include <qstring.h>
#include <qtmetamacros.h>
#include <qwayland-server-xdg-shell.h>
#include <wayland-server-core.h>
#include <wayland-server-protocol.h>

#include "compositor.hpp"
#include "launcher.hpp"
#include "seat.hpp"
#include "surface.hpp"

namespace qs::sandbox {

XdgWmBase::XdgWmBase(wl_display* display)
    : QtWaylandServer::xdg_wm_base(display, std::min(3, interfaceVersion())) {}

void XdgWmBase::xdg_wm_base_destroy(Resource* resource) { wl_resource_destroy(resource->handle); }

void XdgWmBase::xdg_wm_base_create_positioner(Resource* resource, uint32_t id) {
	new XdgPositioner(resource->client(), id, resource->version());
}

void XdgWmBase::xdg_wm_base_get_xdg_surface(Resource* resource, uint32_t id, wl_resource* surface) {
	auto* target = Surface::fromResource(surface);
	if (!target) return;

	if (target->role()) {
		wl_resource_post_error(resource->handle, error_role, "the surface already has a role");
		return;
	}

	if (target->hasContent()) {
		wl_resource_post_error(
		    resource->handle,
		    error_invalid_surface_state,
		    "the surface already has a buffer"
		);

		return;
	}

	new XdgSurface(target, resource->client(), id, resource->version());
}

QRect PopupPlacement::geometry() const {
	const auto edge = [](uint32_t value, bool vertical) {
		// -1 for the top or the left, 1 for the bottom or the right, 0 for neither.
		using Anchor = QtWaylandServer::xdg_positioner::anchor;
		switch (value) {
		case Anchor::anchor_top: return vertical ? -1 : 0;
		case Anchor::anchor_bottom: return vertical ? 1 : 0;
		case Anchor::anchor_left: return vertical ? 0 : -1;
		case Anchor::anchor_right: return vertical ? 0 : 1;
		case Anchor::anchor_top_left: return -1;
		case Anchor::anchor_bottom_left: return vertical ? 1 : -1;
		case Anchor::anchor_top_right: return vertical ? -1 : 1;
		case Anchor::anchor_bottom_right: return 1;
		default: return 0;
		}
	};

	const auto along = [](int start, int length, int side, int size, int gravity) {
		const auto point = side < 0 ? start : side > 0 ? start + length : start + length / 2;
		return gravity < 0 ? point - size : gravity > 0 ? point : point - size / 2;
	};

	const auto& rect = this->anchorRect;

	return QRect(
	    along(
	        rect.x(),
	        rect.width(),
	        edge(this->anchor, false),
	        this->size.width(),
	        edge(this->gravity, false)
	    ) + this->offset.x(),
	    along(
	        rect.y(),
	        rect.height(),
	        edge(this->anchor, true),
	        this->size.height(),
	        edge(this->gravity, true)
	    ) + this->offset.y(),
	    this->size.width(),
	    this->size.height()
	);
}

XdgPositioner::XdgPositioner(wl_client* client, uint32_t id, int version)
    : QtWaylandServer::xdg_positioner(client, id, version) {}

XdgPositioner* XdgPositioner::fromResource(wl_resource* resource) {
	if (!resource) return nullptr;
	auto* object = QtWaylandServer::xdg_positioner::Resource::fromResource(resource);
	return object ? static_cast<XdgPositioner*>(object->xdg_positioner_object) : nullptr; // NOLINT
}

void XdgPositioner::xdg_positioner_set_size(Resource* resource, int32_t width, int32_t height) {
	if (width <= 0 || height <= 0) {
		wl_resource_post_error(resource->handle, error_invalid_input, "size must be positive");
		return;
	}

	this->mPlacement.size =
	    QSize(std::min(width, limits::MAX_POPUP_AXIS), std::min(height, limits::MAX_POPUP_AXIS));
}

void XdgPositioner::xdg_positioner_set_anchor_rect(
    Resource* resource,
    int32_t x,
    int32_t y,
    int32_t width,
    int32_t height
) {
	if (width < 0 || height < 0) {
		wl_resource_post_error(resource->handle, error_invalid_input, "anchor rect is negative");
		return;
	}

	const auto bound = [](int32_t value) {
		return std::clamp(value, -limits::MAX_BUFFER_AXIS, limits::MAX_BUFFER_AXIS);
	};

	// An empty rect is a point, which QRect only takes as one by one.
	this->mPlacement.anchorRect =
	    QRect(bound(x), bound(y), std::max(1, bound(width)), std::max(1, bound(height)));
}

void XdgPositioner::xdg_positioner_set_anchor(Resource* resource, uint32_t anchor) {
	if (anchor > anchor_bottom_right) {
		wl_resource_post_error(resource->handle, error_invalid_input, "not an anchor");
		return;
	}

	this->mPlacement.anchor = anchor;
}

void XdgPositioner::xdg_positioner_set_gravity(Resource* resource, uint32_t gravity) {
	if (gravity > gravity_bottom_right) {
		wl_resource_post_error(resource->handle, error_invalid_input, "not a gravity");
		return;
	}

	this->mPlacement.gravity = gravity;
}

void XdgPositioner::xdg_positioner_set_constraint_adjustment(
    Resource* /*resource*/,
    uint32_t adjustment
) {
	this->mPlacement.adjustment = adjustment & 0x3fU;
}

void XdgPositioner::xdg_positioner_set_offset(Resource* /*resource*/, int32_t x, int32_t y) {
	const auto bound = [](int32_t value) {
		return std::clamp(value, -limits::MAX_POPUP_OFFSET, limits::MAX_POPUP_OFFSET);
	};

	this->mPlacement.offset = QPoint(bound(x), bound(y));
}

void XdgPositioner::xdg_positioner_destroy_resource(Resource* /*resource*/) { delete this; }

void XdgPositioner::xdg_positioner_destroy(Resource* resource) {
	wl_resource_destroy(resource->handle);
}

XdgSurface* XdgSurface::fromResource(wl_resource* resource) {
	if (!resource) return nullptr;
	auto* object = QtWaylandServer::xdg_surface::Resource::fromResource(resource);
	return object ? static_cast<XdgSurface*>(object->xdg_surface_object) : nullptr; // NOLINT
}

XdgSurface::XdgSurface(Surface* surface, wl_client* client, uint32_t id, int version)
    : QtWaylandServer::xdg_surface(client, id, version)
    , mSurface(surface) {
	surface->setRole(this);
}

XdgSurface::~XdgSurface() {
	if (this->toplevel) this->toplevel->xdgSurfaceDestroyed();
	if (this->popup) this->popup->xdgSurfaceDestroyed();
	if (this->mSurface) this->mSurface->setRole(nullptr);
}

void XdgSurface::xdg_surface_destroy_resource(Resource* /*resource*/) { delete this; }

void XdgSurface::xdg_surface_destroy(Resource* resource) {
	if (this->toplevel || this->popup) {
		wl_resource_post_error(
		    resource->handle,
		    error_defunct_role_object,
		    "the role object must be destroyed first"
		);

		return;
	}

	wl_resource_destroy(resource->handle);
}

void XdgSurface::xdg_surface_get_toplevel(Resource* resource, uint32_t id) {
	if (this->toplevel || this->popup || !this->mSurface) {
		wl_resource_post_error(resource->handle, error_already_constructed, "already has a role");
		return;
	}

	this->toplevel = new Toplevel(this, resource->client(), id, resource->version());
}

void XdgSurface::xdg_surface_get_popup(
    Resource* resource,
    uint32_t id,
    wl_resource* parent,
    wl_resource* positioner
) {
	if (this->toplevel || this->popup || !this->mSurface) {
		wl_resource_post_error(resource->handle, error_already_constructed, "already has a role");
		return;
	}

	auto* rules = XdgPositioner::fromResource(positioner);

	if (!rules || !rules->placement().isComplete()) {
		wl_resource_post_error(
		    resource->handle,
		    QtWaylandServer::xdg_wm_base::error_invalid_positioner,
		    "the positioner has no size or no anchor rect"
		);

		return;
	}

	auto* session = this->mSurface->session();
	if (session && !session->countCost(limits::COMMITS_PER_WINDOW)) return;

	// A popup of a popup has nowhere to go: only what goes with a toplevel is shown, or with
	// a layer surface, which says so itself after this.
	auto* owner = XdgSurface::fromResource(parent);
	auto* toplevel = owner ? owner->currentToplevel() : nullptr;

	this->popup = new Popup(
	    this,
	    toplevel ? toplevel->popupSet() : nullptr,
	    parent == nullptr,
	    rules->placement(),
	    resource->client(),
	    id,
	    resource->version()
	);
}

void XdgSurface::xdg_surface_set_window_geometry(
    Resource* /*resource*/,
    int32_t /*x*/,
    int32_t /*y*/,
    int32_t /*width*/,
    int32_t /*height*/
) {}

void XdgSurface::xdg_surface_ack_configure(Resource* /*resource*/, uint32_t serial) {
	const auto index = this->pendingSerials.indexOf(serial);
	if (index == -1) return;

	// Acknowledging one covers the ones sent before it.
	this->pendingSerials.remove(0, index + 1);
	this->configured = true;
}

void XdgSurface::sendConfigure() {
	const auto serial = Compositor::instance()->nextSerial();
	// A client that never acknowledges does not get to grow this.
	if (this->pendingSerials.size() >= 32) this->pendingSerials.removeFirst();
	this->pendingSerials.append(serial);
	this->configureSent = true;
	this->send_configure(serial);
}

bool XdgSurface::beforeCommit(bool attachesBuffer) {
	if (!attachesBuffer || this->configured) return true;

	wl_resource_post_error(
	    this->resource()->handle,
	    error_unconfigured_buffer,
	    "a buffer was attached before the first configure was acknowledged"
	);

	return false;
}

void XdgSurface::afterCommit() {
	if (!this->mSurface) return;
	if (this->toplevel) this->toplevel->commitSizeBounds();

	if (!this->mSurface->hasContent()) {
		// Unmapping takes the surface back to before its first configure.
		if (this->toplevel) this->toplevel->setMapped(false);
		if (this->popup) this->popup->setMapped(false);
		if (this->configured) {
			this->configureSent = false;
			this->pendingSerials.clear();
		}

		this->configured = false;

		if (!this->configureSent && this->toplevel) this->toplevel->sendInitialConfigure();
		if (!this->configureSent && this->popup) this->popup->sendInitialConfigure();
		return;
	}

	if (this->toplevel) this->toplevel->setMapped(true);
	if (this->popup) this->popup->setMapped(true);
}

void XdgSurface::surfaceDestroyed() {
	this->mSurface = nullptr;
	if (this->toplevel) this->toplevel->setMapped(false);
	if (this->popup) this->popup->setMapped(false);
}

Toplevel::Toplevel(XdgSurface* xdgSurface, wl_client* client, uint32_t id, int version)
    : QtWaylandServer::xdg_toplevel(client, id, version)
    , xdgSurface(xdgSurface)
    , session(xdgSurface->surface()->session()) {
	if (this->session) this->session->addToplevel(this);
}

Toplevel::~Toplevel() {
	// Nothing below may send to the resource, which is already going away.
	auto* xdgSurface = this->xdgSurface;
	this->xdgSurface = nullptr;

	emit this->toplevelDestroyed();
	if (this->session) this->session->removeToplevel(this);
	if (xdgSurface) xdgSurface->toplevelDestroyed();
}

void Toplevel::xdg_toplevel_destroy_resource(Resource* /*resource*/) { delete this; }
void Toplevel::xdg_toplevel_destroy(Resource* resource) { wl_resource_destroy(resource->handle); }

void Toplevel::xdg_toplevel_set_title(Resource* /*resource*/, const QString& title) {
	const auto trimmed = title.left(limits::MAX_TITLE_LENGTH);
	if (trimmed == this->mTitle) return;

	// The item that shows the window finds it by this name, and opens its popups again.
	const auto popups = static_cast<int>(this->popups().size());
	const auto cost = 1 + popups * limits::COMMITS_PER_WINDOW;
	if (this->session && !this->session->countCost(cost)) return;

	this->mTitle = trimmed;
	emit this->titleChanged();
	if (this->session) this->session->toplevelRenamed();
}

// Read when the window first shows. One that names itself otherwise later stays what it was.
void Toplevel::xdg_toplevel_set_app_id(Resource* /*resource*/, const QString& appId) {
	if (this->mMapped) return;
	this->floating = !appId.isEmpty() && appId != QLatin1String(SURFACE_APP_ID);
}

void Toplevel::xdg_toplevel_set_min_size(Resource* /*resource*/, int32_t width, int32_t height) {
	const auto bound = [](int32_t value) { return std::clamp(value, 0, limits::MAX_BUFFER_AXIS); };
	this->pendingMinimumSize = QSize(bound(width), bound(height));
}

void Toplevel::xdg_toplevel_set_max_size(Resource* /*resource*/, int32_t width, int32_t height) {
	const auto bound = [](int32_t value) { return std::clamp(value, 0, limits::MAX_BUFFER_AXIS); };
	this->pendingMaximumSize = QSize(bound(width), bound(height));
}

void Toplevel::commitSizeBounds() {
	const auto same = this->pendingMinimumSize == this->mMinimumSize
	               && this->pendingMaximumSize == this->mMaximumSize;
	if (same) return;
	this->mMinimumSize = this->pendingMinimumSize;
	this->mMaximumSize = this->pendingMaximumSize;
	emit this->sizeBoundsChanged();
}

void Toplevel::setMapped(bool mapped) {
	if (mapped == this->mMapped) return;
	this->mMapped = mapped;

	if (!mapped) {
		this->initialConfigureSent = false;
		this->mPopups.dismissAll();
	}

	if (mapped) {
		if (auto* surface = this->surface()) surface->enterOutput();
		if (this->session) this->session->windowMapped();
	}

	emit this->mappedChanged();
}

void Toplevel::setRequestedSize(const QObject* viewer, QSize size) {
	this->sizedBy = viewer;
	this->changeRequestedSize(size);
}

void Toplevel::releaseRequestedSize(const QObject* viewer) {
	if (viewer != this->sizedBy) return;
	this->sizedBy = nullptr;
	emit this->requestedSizeReleased();
	if (!this->sizedBy) this->changeRequestedSize(QSize());
}

void Toplevel::offerRequestedSize(const QObject* viewer) {
	if (viewer == this->sizedBy) emit this->requestedSizeReleased();
}

void Toplevel::changeRequestedSize(QSize size) {
	if (size.isEmpty()) size = QSize(0, 0);
	if (size == this->requestedSize) return;
	this->requestedSize = size;
	if (this->initialConfigureSent) this->sendConfigure();
}

void Toplevel::setActivated(bool activated) {
	if (activated == this->activated) return;
	this->activated = activated;
	if (this->initialConfigureSent) this->sendConfigure();
}

void Toplevel::sendInitialConfigure() {
	this->initialConfigureSent = true;
	this->sendConfigure();
}

void Toplevel::sendConfigure() {
	if (!this->xdgSurface) return;

	QByteArray states;

	if (this->activated) {
		uint32_t state = state_activated;
		states.append(reinterpret_cast<const char*>(&state), sizeof(state)); // NOLINT
	}

	// Tells a window the shell sizes that its size is not its own to choose.
	if (!this->floating && !this->requestedSize.isEmpty()) {
		uint32_t state = state_maximized;
		states.append(reinterpret_cast<const char*>(&state), sizeof(state)); // NOLINT
	}

	this->send_configure(this->requestedSize.width(), this->requestedSize.height(), states);
	this->xdgSurface->sendConfigure();
	Compositor::instance()->scheduleFlush();
}

void Toplevel::sendClose() {
	this->send_close();
	Compositor::instance()->scheduleFlush();
}

void PopupSet::dismissAll() const {
	const auto open = this->popups;
	for (auto* popup: open) popup->dismiss();
}

bool PopupSet::add(Popup* popup) {
	if (this->popups.size() >= limits::MAX_POPUPS) return false;
	this->popups.append(popup);
	emit this->added(popup);
	return true;
}

Popup::Popup(
    XdgSurface* xdgSurface,
    PopupSet* parent,
    bool adoptable,
    const PopupPlacement& placement,
    wl_client* client,
    uint32_t id,
    int version
)
    : QtWaylandServer::xdg_popup(client, id, version)
    , xdgSurface(xdgSurface)
    , mPlacement(placement)
    , adoptable(adoptable && !parent) {
	if (parent) {
		if (parent->add(this)) this->parent = parent;
		else this->dismiss();
	} else if (!this->adoptable) {
		this->dismiss();
	}
}

Popup::~Popup() {
	emit this->popupDestroyed();
	if (this->parent) this->parent->remove(this);
	if (this->xdgSurface) this->xdgSurface->popupDestroyed();
}

Popup* Popup::fromResource(wl_resource* resource) {
	if (!resource) return nullptr;
	auto* object = QtWaylandServer::xdg_popup::Resource::fromResource(resource);
	return object ? static_cast<Popup*>(object->xdg_popup_object) : nullptr; // NOLINT
}

void Popup::adopt(PopupSet* parent) {
	if (!this->adoptable || this->dismissed || !parent) return;
	this->adoptable = false;

	if (parent->add(this)) this->parent = parent;
	else this->dismiss();
}

void Popup::xdg_popup_destroy_resource(Resource* /*resource*/) { delete this; }
void Popup::xdg_popup_destroy(Resource* resource) { wl_resource_destroy(resource->handle); }

void Popup::xdg_popup_grab(Resource* resource, wl_resource* /*seat*/, uint32_t serial) {
	// Before it is shown, as the protocol has it. The shell's own popup takes the grab.
	if (this->mMapped) return;

	// Only in answer to a click or a key the worker was just given: a popup that takes the
	// keyboard and the pointer is not a worker's to bring up at a time of its choosing.
	if (!Compositor::instance()->seat()->tookInput(resource->client(), serial)) {
		this->dismiss();
		return;
	}

	this->mGrab = true;
	this->grabSerial = serial;
	emit this->grabChanged();
}

void Popup::xdg_popup_reposition(Resource* resource, wl_resource* positioner, uint32_t token) {
	auto* rules = XdgPositioner::fromResource(positioner);
	if (!rules || !rules->placement().isComplete() || this->dismissed) return;

	this->mPlacement = rules->placement();
	if (resource->version() >= 3) this->send_repositioned(token);
	this->sendPlacement();
	emit this->placementChanged();
}

void Popup::setMapped(bool mapped) {
	if (mapped == this->mMapped || (mapped && this->dismissed)) return;

	// The shell opens a window for it again. The first one was counted when it was made.
	if (mapped && this->shownBefore) {
		auto* surface = this->surface();
		auto* session = surface ? surface->session() : nullptr;
		if (session && !session->countCost(limits::COMMITS_PER_WINDOW)) return;
	}

	this->shownBefore = this->shownBefore || mapped;

	// Held back until long after the press, or shown a second time, it does not answer one.
	if (this->mGrab && (!mapped || !this->answersPress())) {
		this->mGrab = false;
		emit this->grabChanged();
	}

	this->mMapped = mapped;
	auto* surface = this->surface();
	if (mapped && surface && surface->session()) surface->session()->windowMapped();
	emit this->mappedChanged();
}

bool Popup::answersPress() {
	return Compositor::instance()->seat()->tookInput(this->resource()->client(), this->grabSerial);
}

void Popup::sendInitialConfigure() {
	// Nothing took it in before it asked to be shown.
	if (this->adoptable) {
		this->adoptable = false;
		this->dismiss();
	}

	if (!this->dismissed) this->sendPlacement();
}

void Popup::sendPlacement() {
	if (!this->xdgSurface) return;

	const auto geometry = this->mPlacement.geometry();
	this->send_configure(geometry.x(), geometry.y(), geometry.width(), geometry.height());
	this->xdgSurface->sendConfigure();
	Compositor::instance()->scheduleFlush();
}

void Popup::dismiss() {
	if (this->dismissed) return;
	this->dismissed = true;
	this->send_popup_done();
	Compositor::instance()->scheduleFlush();

	if (this->mMapped) {
		this->mMapped = false;
		emit this->mappedChanged();
	}
}

} // namespace qs::sandbox
