#include "layershell.hpp"
#include <algorithm>
#include <cstdint>
#include <utility>

#include <qguiapplication.h>
#include <qmargins.h>
#include <qobject.h>
#include <qregularexpression.h>
#include <qscreen.h>
#include <qsize.h>
#include <qstring.h>
#include <qtmetamacros.h>
#include <qwayland-server-wlr-layer-shell-unstable-v1.h>
#include <wayland-server-core.h>
#include <wayland-server-protocol.h>

#include "compositor.hpp"
#include "surface.hpp"
#include "xdgshell.hpp"

namespace qs::sandbox {

namespace {
// What the shell passes on to its own compositor as the window's namespace.
QString cleanNamespace(const QString& ns) {
	static const auto allowed = QRegularExpression(QStringLiteral("\\A[A-Za-z0-9_:-]+\\z"));
	const auto fits = !ns.isEmpty() && ns.size() <= limits::MAX_NAMESPACE_LENGTH;
	return fits && allowed.match(ns).hasMatch() ? ns : QStringLiteral("plugin");
}

int bound(int value, int low) { return std::clamp(value, low, limits::MAX_BUFFER_AXIS); }
} // namespace

LayerShell::LayerShell(wl_display* display)
    : QtWaylandServer::zwlr_layer_shell_v1(display, std::min(5, interfaceVersion())) {}

void LayerShell::zwlr_layer_shell_v1_destroy(Resource* resource) {
	wl_resource_destroy(resource->handle);
}

void LayerShell::zwlr_layer_shell_v1_get_layer_surface(
    Resource* resource,
    uint32_t id,
    wl_resource* surface,
    wl_resource* output,
    uint32_t layer,
    const QString& ns
) {
	auto* target = Surface::fromResource(surface);
	if (!target) return;

	if (target->role()) {
		wl_resource_post_error(resource->handle, error_role, "the surface already has a role");
		return;
	}

	if (target->hasContent()) {
		wl_resource_post_error(
		    resource->handle,
		    error_already_constructed,
		    "the surface already has a buffer"
		);

		return;
	}

	if (layer > layer_overlay) {
		wl_resource_post_error(resource->handle, error_invalid_layer, "not a layer");
		return;
	}

	auto* made = new LayerSurface(
	    target,
	    Output::screenOf(output),
	    layer,
	    cleanNamespace(ns),
	    resource->client(),
	    id,
	    resource->version()
	);

	// It named a screen that has gone since.
	if (output && !made->screen()) made->close();
}

LayerSurface::LayerSurface(
    Surface* surface,
    QScreen* screen,
    uint32_t layer,
    QString ns,
    wl_client* client,
    uint32_t id,
    int version
)
    : QtWaylandServer::zwlr_layer_surface_v1(client, id, version)
    , mSurface(surface)
    , session(surface->session())
    , mScreen(screen)
    , mNamespace(std::move(ns)) {
	this->pending.layer = layer;
	this->current.layer = layer;
	surface->setRole(this);

	if (!this->session || !this->session->layerSurfaces() || !this->session->addLayer(this)) {
		this->session = nullptr;
		this->close();
		return;
	}

	if (screen) {
		QObject::connect(qGuiApp, &QGuiApplication::screenRemoved, this, [this](QScreen* removed) {
			if (removed == this->mScreen) this->close();
		});
	}
}

LayerSurface::~LayerSurface() {
	emit this->layerSurfaceDestroyed();
	if (this->session) this->session->removeLayer(this);
	if (this->mSurface) this->mSurface->setRole(nullptr);
}

void LayerSurface::zwlr_layer_surface_v1_destroy_resource(Resource* /*resource*/) { delete this; }

void LayerSurface::zwlr_layer_surface_v1_destroy(Resource* resource) {
	wl_resource_destroy(resource->handle);
}

void LayerSurface::zwlr_layer_surface_v1_set_size(
    Resource* /*resource*/,
    uint32_t width,
    uint32_t height
) {
	const auto limit = static_cast<uint32_t>(limits::MAX_BUFFER_AXIS);
	this->pending.size =
	    QSize(static_cast<int>(std::min(width, limit)), static_cast<int>(std::min(height, limit)));
}

void LayerSurface::zwlr_layer_surface_v1_set_anchor(Resource* resource, uint32_t anchor) {
	// Past the four edges, each a bit.
	if (anchor > 15U) {
		wl_resource_post_error(resource->handle, error_invalid_anchor, "not an anchor");
		return;
	}

	this->pending.anchor = anchor;
}

void LayerSurface::zwlr_layer_surface_v1_set_exclusive_zone(Resource* /*resource*/, int32_t zone) {
	this->pending.exclusiveZone = bound(zone, -1);
}

void LayerSurface::zwlr_layer_surface_v1_set_margin(
    Resource* /*resource*/,
    int32_t top,
    int32_t right,
    int32_t bottom,
    int32_t left
) {
	const auto low = -limits::MAX_BUFFER_AXIS;
	this->pending.margins =
	    QMargins(bound(left, low), bound(top, low), bound(right, low), bound(bottom, low));
}

void LayerSurface::zwlr_layer_surface_v1_set_keyboard_interactivity(
    Resource* resource,
    uint32_t keyboard
) {
	const auto highest = resource->version() >= 4 ? keyboard_interactivity_on_demand
	                                              : keyboard_interactivity_exclusive;

	if (keyboard > highest) {
		wl_resource_post_error(
		    resource->handle,
		    error_invalid_keyboard_interactivity,
		    "not a keyboard interactivity"
		);

		return;
	}

	this->pending.keyboard = keyboard;
}

void LayerSurface::zwlr_layer_surface_v1_set_layer(Resource* resource, uint32_t layer) {
	if (layer > QtWaylandServer::zwlr_layer_shell_v1::layer_overlay) {
		wl_resource_post_error(
		    resource->handle,
		    QtWaylandServer::zwlr_layer_shell_v1::error_invalid_layer,
		    "not a layer"
		);

		return;
	}

	this->pending.layer = layer;
}

// The shell's own window takes the edge its anchors give it, which is the only edge this
// may name.
void LayerSurface::zwlr_layer_surface_v1_set_exclusive_edge(Resource* resource, uint32_t edge) {
	const auto single = edge == 0 || edge == anchor_top || edge == anchor_bottom
	                 || edge == anchor_left || edge == anchor_right;

	if (!single) {
		wl_resource_post_error(resource->handle, error_invalid_exclusive_edge, "not one edge");
	}
}

void LayerSurface::zwlr_layer_surface_v1_get_popup(Resource* /*resource*/, wl_resource* popup) {
	auto* target = Popup::fromResource(popup);
	if (!target) return;

	// One that goes with a window the shell does not show never shows either.
	if (this->closed) target->dismiss();
	else target->adopt(&this->mPopups);
}

void LayerSurface::zwlr_layer_surface_v1_ack_configure(Resource* /*resource*/, uint32_t serial) {
	const auto index = this->pendingSerials.indexOf(serial);
	if (index == -1) return;

	// Acknowledging one covers the ones sent before it.
	this->pendingSerials.remove(0, index + 1);
	this->configured = true;
}

void LayerSurface::configure(QSize size) {
	if (this->closed || !this->announced) return;

	size = QSize(bound(size.width(), 1), bound(size.height(), 1));
	if (this->configureSent && size == this->configuredSize) return;

	const auto serial = Compositor::instance()->nextSerial();
	// A worker that never acknowledges does not get to grow this.
	if (this->pendingSerials.size() >= 32) this->pendingSerials.removeFirst();
	this->pendingSerials.append(serial);
	this->configureSent = true;
	this->configuredSize = size;
	this->send_configure(
	    serial,
	    static_cast<uint32_t>(size.width()),
	    static_cast<uint32_t>(size.height())
	);
	Compositor::instance()->scheduleFlush();
}

void LayerSurface::close() {
	if (this->closed) return;
	this->closed = true;
	this->send_closed();
	Compositor::instance()->scheduleFlush();
	this->setMapped(false);
	emit this->layerClosed();
}

bool LayerSurface::beforeCommit(bool attachesBuffer) {
	// It may not have heard yet that it was closed. Nothing of it is shown again.
	if (this->closed) return true;

	if (attachesBuffer && !this->configured) {
		wl_resource_post_error(
		    this->resource()->handle,
		    error_invalid_surface_state,
		    "a buffer was attached before the first configure was acknowledged"
		);

		return false;
	}

	const auto& asked = this->pending;
	const auto across = (asked.anchor & anchor_left) != 0 && (asked.anchor & anchor_right) != 0;
	const auto along = (asked.anchor & anchor_top) != 0 && (asked.anchor & anchor_bottom) != 0;

	if ((asked.size.width() == 0 && !across) || (asked.size.height() == 0 && !along)) {
		wl_resource_post_error(
		    this->resource()->handle,
		    error_invalid_size,
		    "a size of zero needs both anchors of its axis"
		);

		return false;
	}

	return true;
}

void LayerSurface::afterCommit() {
	if (this->closed || !this->mSurface) return;

	const auto changed = this->pending != this->current;
	this->current = this->pending;

	if (this->mSurface->hasContent()) {
		this->setMapped(true);
		if (changed) emit this->stateChanged();
		return;
	}

	// Taking its buffer away takes the surface back to before its first commit. The next
	// one without a buffer asks to be shown again.
	if (this->mMapped) {
		this->configured = false;
		this->configureSent = false;
		this->announced = false;
		this->pendingSerials.clear();
		this->setMapped(false);
		return;
	}

	if (!this->announced) {
		this->announced = true;
		if (this->session) this->session->announceLayer(this);
	} else if (changed) {
		emit this->stateChanged();
	}
}

void LayerSurface::surfaceDestroyed() {
	this->mSurface = nullptr;
	this->setMapped(false);
}

void LayerSurface::setMapped(bool mapped) {
	if (mapped == this->mMapped) return;
	this->mMapped = mapped;
	if (!mapped) this->mPopups.dismissAll();
	if (mapped && this->mSurface) this->mSurface->enterOutput(this->mScreen);
	if (mapped && this->session) this->session->windowMapped();
	emit this->mappedChanged();
}

} // namespace qs::sandbox
