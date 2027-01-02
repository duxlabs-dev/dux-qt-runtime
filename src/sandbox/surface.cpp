#include "surface.hpp"
#include <algorithm>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <memory>
#include <utility>

#include <qimage.h>
#include <qlist.h>
#include <qnumeric.h>
#include <qrect.h>
#include <qregion.h>
#include <qscreen.h>
#include <qsize.h>
#include <qstring.h>
#include <qtmetamacros.h>
#include <qtypes.h>
#include <qwayland-server-fractional-scale-v1.h>
#include <qwayland-server-viewporter.h>
#include <qwayland-server-wayland.h>
#include <wayland-server-core.h>
#include <wayland-server-protocol.h>
#include <wayland-util.h>

#include "compositor.hpp"
#ifdef QS_SANDBOX_DMABUF
#include "dmabuf.hpp"
#endif
#include "shm.hpp"
#include "surfaceviewer.hpp"

namespace qs::sandbox {

namespace {
// Coordinates a client may send for a rect, wide enough for the largest buffer.
constexpr int COORD_LIMIT = 1024 * 1024;
// GPU buffers a surface keeps from its worker for viewers that still sample them.
constexpr size_t MAX_RETIRED = 2;

// One count for all surfaces: an item that goes from one to another has to see a change.
quint64 nextContentSerial() {
	static quint64 serial = 0;
	return ++serial;
}

QRect clampRect(int32_t x, int32_t y, int32_t w, int32_t h) {
	if (w <= 0 || h <= 0) return {};

	const auto left = std::clamp(x, -COORD_LIMIT, COORD_LIMIT);
	const auto top = std::clamp(y, -COORD_LIMIT, COORD_LIMIT);
	const auto right = static_cast<int>(
	    std::clamp(static_cast<qint64>(x) + w, -1LL * COORD_LIMIT, 1LL * COORD_LIMIT)
	);
	const auto bottom = static_cast<int>(
	    std::clamp(static_cast<qint64>(y) + h, -1LL * COORD_LIMIT, 1LL * COORD_LIMIT)
	);

	return QRect(left, top, right - left, bottom - top);
}
} // namespace

ResourceRef::ResourceRef() {
	this->listener.ref = this;
	this->listener.listener.notify = &ResourceRef::onDestroyed;
	wl_list_init(&this->listener.listener.link);
}

ResourceRef::~ResourceRef() { this->set(nullptr); }

void ResourceRef::set(wl_resource* resource) {
	if (this->resource) {
		wl_list_remove(&this->listener.listener.link);
		wl_list_init(&this->listener.listener.link);
	}

	this->resource = resource;
	if (resource) wl_resource_add_destroy_listener(resource, &this->listener.listener);
}

void ResourceRef::onDestroyed(wl_listener* listener, void* /*data*/) {
	// The wl_listener is the first member of Listener.
	auto* ref = reinterpret_cast<Listener*>(listener)->ref; // NOLINT
	wl_list_remove(&ref->listener.listener.link);
	wl_list_init(&ref->listener.listener.link);
	ref->resource = nullptr;
}

Region::Region(ClientSession* session, wl_client* client, uint32_t id, int version)
    : QtWaylandServer::wl_region(client, id, version)
    , session(session) {}

Region::~Region() {
	if (this->session) this->session->adjustRegions(-1);
}

Region* Region::fromResource(wl_resource* resource) {
	auto* res = Resource::fromResource(resource);
	return res ? static_cast<Region*>(res->object()) : nullptr; // NOLINT
}

void Region::region_destroy_resource(Resource* /*resource*/) { delete this; }
void Region::region_destroy(Resource* resource) { wl_resource_destroy(resource->handle); }

void Region::region_add(Resource* resource, int32_t x, int32_t y, int32_t w, int32_t h) {
	this->mRegion += clampRect(x, y, w, h);

	if (this->mRegion.rectCount() > limits::MAX_REGION_RECTS) {
		if (auto* session = ClientSession::fromClient(resource->client())) {
			session->kick("region too complex");
		}
	}
}

void Region::region_subtract(Resource* resource, int32_t x, int32_t y, int32_t w, int32_t h) {
	this->mRegion -= clampRect(x, y, w, h);

	if (this->mRegion.rectCount() > limits::MAX_REGION_RECTS) {
		if (auto* session = ClientSession::fromClient(resource->client())) {
			session->kick("region too complex");
		}
	}
}

Viewport::Viewport(Surface* surface, wl_client* client, uint32_t id, int version)
    : QtWaylandServer::wp_viewport(client, id, version)
    , surface(surface) {
	surface->setViewport(this);
}

Viewport::~Viewport() {
	if (!this->surface) return;
	this->surface->setViewport(nullptr);
	this->surface->setPendingDestination(QSize());
}

void Viewport::wp_viewport_destroy_resource(Resource* /*resource*/) { delete this; }
void Viewport::wp_viewport_destroy(Resource* resource) { wl_resource_destroy(resource->handle); }

void Viewport::wp_viewport_set_source(
    Resource* resource,
    wl_fixed_t x,
    wl_fixed_t y,
    wl_fixed_t width,
    wl_fixed_t height
) {
	// Cropping is not implemented; only unsetting it is accepted.
	const auto unset = x == wl_fixed_from_int(-1) && y == wl_fixed_from_int(-1)
	                && width == wl_fixed_from_int(-1) && height == wl_fixed_from_int(-1);

	if (!unset) {
		wl_resource_post_error(
		    resource->handle,
		    error_bad_value,
		    "source rectangles are not supported"
		);
	}
}

void Viewport::wp_viewport_set_destination(Resource* resource, int32_t width, int32_t height) {
	if (!this->surface) {
		wl_resource_post_error(resource->handle, error_no_surface, "the surface is gone");
		return;
	}

	if (width == -1 && height == -1) {
		this->surface->setPendingDestination(QSize());
		return;
	}

	if (width <= 0 || height <= 0 || width > limits::MAX_BUFFER_AXIS
	    || height > limits::MAX_BUFFER_AXIS)
	{
		wl_resource_post_error(resource->handle, error_bad_value, "invalid destination size");
		return;
	}

	this->surface->setPendingDestination(QSize(width, height));
}

Viewporter::Viewporter(wl_display* display): QtWaylandServer::wp_viewporter(display, 1) {}

void Viewporter::wp_viewporter_destroy(Resource* resource) {
	wl_resource_destroy(resource->handle);
}

void Viewporter::wp_viewporter_get_viewport(Resource* resource, uint32_t id, wl_resource* surface) {
	auto* target = Surface::fromResource(surface);
	if (!target) return;

	if (target->currentViewport()) {
		wl_resource_post_error(
		    resource->handle,
		    error_viewport_exists,
		    "the surface already has a viewport"
		);

		return;
	}

	new Viewport(target, resource->client(), id, resource->version());
}

FractionalScale::FractionalScale(Surface* surface, wl_client* client, uint32_t id, int version)
    : QtWaylandServer::wp_fractional_scale_v1(client, id, version)
    , surface(surface) {
	surface->setFractionalScale(this);
	surface->sendPreferredScale();
}

FractionalScale::~FractionalScale() {
	if (this->surface) this->surface->setFractionalScale(nullptr);
}

void FractionalScale::wp_fractional_scale_v1_destroy_resource(Resource* /*resource*/) {
	delete this;
}

void FractionalScale::wp_fractional_scale_v1_destroy(Resource* resource) {
	wl_resource_destroy(resource->handle);
}

FractionalScaleManager::FractionalScaleManager(wl_display* display)
    : QtWaylandServer::wp_fractional_scale_manager_v1(display, 1) {}

void FractionalScaleManager::wp_fractional_scale_manager_v1_destroy(Resource* resource) {
	wl_resource_destroy(resource->handle);
}

void FractionalScaleManager::wp_fractional_scale_manager_v1_get_fractional_scale(
    Resource* resource,
    uint32_t id,
    wl_resource* surface
) {
	auto* target = Surface::fromResource(surface);
	if (!target) return;

	if (target->currentFractionalScale()) {
		wl_resource_post_error(
		    resource->handle,
		    error_fractional_scale_exists,
		    "the surface already has a fractional scale object"
		);

		return;
	}

	new FractionalScale(target, resource->client(), id, resource->version());
}

Output::Output(wl_display* display, QScreen* screen)
    : QtWaylandServer::wl_output(display, std::min(4, interfaceVersion()))
    , mScreen(screen) {
	static quint64 last = 0;
	this->mNumber = ++last;
}

QScreen* Output::screenOf(wl_resource* resource) {
	if (!resource) return nullptr;
	auto* object = QtWaylandServer::wl_output::Resource::fromResource(resource);
	if (!object || !object->output_object) return nullptr;
	return static_cast<Output*>(object->output_object)->mScreen; // NOLINT
}

void Output::output_bind_resource(Resource* resource) {
	this->sendState(resource);

	// What is shown on it already, as on a screen that was just plugged in.
	struct Bound {
		const Output* output;
		wl_resource* resource;
	} bound = {.output = this, .resource = resource->handle};

	wl_client_for_each_resource(
	    resource->client(),
	    [](wl_resource* other, void* data) {
		    const auto* bound = static_cast<Bound*>(data);

		    if (strcmp(wl_resource_get_class(other), "wl_surface") == 0) {
			    auto* surface = Surface::fromResource(other);
			    if (surface) surface->outputBound(bound->output, bound->resource);
		    }

		    return WL_ITERATOR_CONTINUE;
	    },
	    &bound
	);
}

void Output::sendChanged() {
	for (auto* resource: this->resourceMap()) this->sendState(resource);
	Compositor::instance()->scheduleFlush();
}

void Output::sendState(Resource* resource) {
	// Without a screen, a fixed size: the real monitors are not that worker's business. With
	// one, its size in the pixels windows are laid out in, at a scale of one: the scale a
	// surface draws at is told to the surface.
	const auto geometry = this->mScreen ? this->mScreen->geometry() : QRect(0, 0, 1920, 1080);
	const auto name = this->mScreen ? this->mScreen->name() : QStringLiteral("sandbox");
	const auto refresh = this->mScreen ? qRound(this->mScreen->refreshRate() * 1000) : 60000;

	this->send_geometry(
	    resource->handle,
	    geometry.x(),
	    geometry.y(),
	    0,
	    0,
	    subpixel_unknown,
	    QStringLiteral("dux"),
	    name,
	    transform_normal
	);

	this->send_mode(
	    resource->handle,
	    mode_current | mode_preferred,
	    geometry.width(),
	    geometry.height(),
	    refresh
	);

	if (resource->version() >= 2) this->send_scale(resource->handle, 1);

	if (resource->version() >= 4) {
		this->send_name(resource->handle, name);
		this->send_description(
		    resource->handle,
		    this->mScreen ? name : QStringLiteral("Sandbox output")
		);
	}

	if (resource->version() >= 2) this->send_done(resource->handle);
}

void Output::output_release(Resource* resource) { wl_resource_destroy(resource->handle); }

Surface::Surface(ClientSession* session, wl_client* client, uint32_t id, int version)
    : QtWaylandServer::wl_surface(client, id, version)
    , mSession(session)
    , mPreferredScale(session->defaultScale()) {
	if (version >= 6) this->sendPreferredScale();
}

Surface::~Surface() {
	emit this->surfaceDestroyed();

	if (this->mRole) this->mRole->surfaceDestroyed();
	if (this->viewport) this->viewport->surfaceDestroyed();
	if (this->fractionalScale) this->fractionalScale->surfaceDestroyed();

	const auto callbacks = this->frameCallbacks + this->pending.frameCallbacks;
	this->frameCallbacks.clear();
	this->pending.frameCallbacks.clear();

	for (auto* callback: callbacks) {
		wl_resource_set_user_data(callback, nullptr);
		wl_resource_destroy(callback);
	}

	if (this->mSession) {
		this->mSession->adjustBytes(-this->mImage.sizeInBytes());
		this->mSession->adjustSurfaces(-1);
	}
}

Surface* Surface::fromResource(wl_resource* resource) {
	auto* res = Resource::fromResource(resource);
	return res ? static_cast<Surface*>(res->object()) : nullptr; // NOLINT
}

void Surface::surface_destroy_resource(Resource* /*resource*/) { delete this; }
void Surface::surface_destroy(Resource* resource) { wl_resource_destroy(resource->handle); }

void Surface::
    surface_attach(Resource* /*resource*/, wl_resource* buffer, int32_t /*x*/, int32_t /*y*/) {
	this->pending.buffer.set(buffer);
	this->pending.attached = true;
}

void Surface::surface_damage(
    Resource* /*resource*/,
    int32_t /*x*/,
    int32_t /*y*/,
    int32_t w,
    int32_t h
) {
	if (w > 0 && h > 0) this->pending.damageAll = true;
}

void Surface::surface_damage_buffer(
    Resource* /*resource*/,
    int32_t x,
    int32_t y,
    int32_t w,
    int32_t h
) {
	if (this->pending.damageAll) return;
	this->pending.damage += clampRect(x, y, w, h);
	if (this->pending.damage.rectCount() > limits::MAX_DAMAGE_RECTS) this->pending.damageAll = true;
}

void Surface::onCallbackDestroyed(wl_resource* resource) {
	auto* surface = static_cast<Surface*>(wl_resource_get_user_data(resource));
	if (!surface) return;
	surface->frameCallbacks.removeOne(resource);
	surface->pending.frameCallbacks.removeOne(resource);
}

void Surface::surface_frame(Resource* resource, uint32_t callback) {
	if (this->pending.frameCallbacks.size() >= limits::MAX_FRAME_CALLBACKS) {
		if (this->mSession) this->mSession->kick("too many frame callbacks");
		return;
	}

	auto* handle = wl_resource_create(resource->client(), &wl_callback_interface, 1, callback);
	if (!handle) {
		wl_client_post_no_memory(resource->client());
		return;
	}

	wl_resource_set_implementation(handle, nullptr, this, &Surface::onCallbackDestroyed);
	this->pending.frameCallbacks.append(handle);
}

void Surface::surface_set_opaque_region(Resource* /*resource*/, wl_resource* /*region*/) {}

void Surface::surface_set_input_region(Resource* /*resource*/, wl_resource* region) {
	auto* source = region ? Region::fromResource(region) : nullptr;
	this->pending.inputRegion = source ? source->region() : QRegion();
	this->pending.inputRegionSet = source != nullptr;
	this->pending.inputRegionChanged = true;
}

void Surface::surface_set_buffer_transform(Resource* resource, int32_t transform) {
	if (transform == WL_OUTPUT_TRANSFORM_NORMAL) return;
	wl_resource_post_error(
	    resource->handle,
	    error_invalid_transform,
	    "buffer transforms are not supported"
	);
}

void Surface::surface_set_buffer_scale(Resource* resource, int32_t scale) {
	if (scale < 1 || scale > 8) {
		wl_resource_post_error(resource->handle, error_invalid_scale, "invalid buffer scale");
		return;
	}

	this->pending.scale = scale;
}

void Surface::surface_offset(Resource* /*resource*/, int32_t /*x*/, int32_t /*y*/) {}

void Surface::surface_commit(Resource* /*resource*/) {
	if (this->mSession && !this->mSession->countCommit()) return;

	const auto attachesBuffer = this->pending.attached && this->pending.buffer.get() != nullptr;
	if (this->mRole && !this->mRole->beforeCommit(attachesBuffer)) return;

	auto changed = false;

	if (this->pending.scale != this->scale) {
		this->scale = this->pending.scale;
		changed = true;
	}

	if (this->pending.destinationSet) {
		this->pending.destinationSet = false;

		if (this->pending.destination != this->destination) {
			this->destination = this->pending.destination;
			changed = true;
		}
	}

	if (this->pending.attached) {
		this->pending.attached = false;
		auto* buffer = this->pending.buffer.get();
		this->pending.buffer.set(nullptr);

		if (buffer) {
			if (!this->applyBuffer(buffer)) return;
		} else {
			this->clearContent();
		}

		changed = true;
	}

	this->pending.damage = QRegion();
	this->pending.damageAll = false;

	const auto inputChanged = this->pending.inputRegionChanged;

	if (inputChanged) {
		this->pending.inputRegionChanged = false;
		this->mInputRegion = this->pending.inputRegion;
		this->inputRegionSet = this->pending.inputRegionSet;
	}

	if (changed) this->updateSize();

	const auto requested = !this->pending.frameCallbacks.isEmpty();
	this->frameCallbacks += this->pending.frameCallbacks;
	this->pending.frameCallbacks.clear();

	// Not shown, it can still draw a few times. The oldest have been waiting for nothing since.
	while (this->frameCallbacks.size() > limits::MAX_FRAME_CALLBACKS) {
		finishCallback(this->frameCallbacks.takeFirst());
	}

	if (this->mRole) this->mRole->afterCommit();
	if (changed) emit this->contentChanged();
	if (inputChanged) emit this->inputRegionChanged();
	if (requested) emit this->frameRequested();
}

QSize Surface::bufferSize() const {
#ifdef QS_SANDBOX_DMABUF
	if (this->mDmabuf) {
		const auto& attributes = this->mDmabuf->attributes;
		return QSize(static_cast<int>(attributes.width), static_cast<int>(attributes.height));
	}
#endif

	return this->mImage.size();
}

void Surface::retireHeldBuffer() {
	this->mDmabuf.reset();
	if (!this->heldBuffer.buffer) return;

	this->heldBuffer.last = this->contentSerial;
	this->retired.push_back(std::exchange(this->heldBuffer, {}));
	this->releaseRetired();
}

void Surface::releaseRetired() {
	const auto release = [](const HeldBuffer& held) {
		if (auto* buffer = held.buffer->get()) wl_buffer_send_release(buffer);
		Compositor::instance()->scheduleFlush();
	};

	std::erase_if(this->retired, [&, this](const HeldBuffer& held) {
		const auto sampled = std::ranges::any_of(this->viewers, [&](const SurfaceViewer* viewer) {
			return viewer->serial >= held.first && viewer->serial <= held.last;
		});

		if (!sampled) release(held);
		return !sampled;
	});

	// Viewers that are not shown stay at what they drew last. They may not leave the worker
	// without a buffer to draw the next frame in.
	while (this->retired.size() > MAX_RETIRED) {
		release(this->retired.front());
		this->retired.erase(this->retired.begin());
	}
}

bool Surface::isSeenBesides(const SurfaceViewer* viewer) const {
	return std::ranges::any_of(this->viewers, [&](const SurfaceViewer* other) {
		return other != viewer && other->showing;
	});
}

void Surface::removeViewer(const SurfaceViewer* viewer) {
	this->viewers.removeAll(viewer);
	this->releaseRetired();
	this->viewersChanged();
}

// It is drawn for the one that shows it at the highest scale. For the others it is scaled down.
void Surface::viewersChanged() {
	const auto less = [](const SurfaceViewer* a, const SurfaceViewer* b) {
		return std::pair(a->showing, a->scale) < std::pair(b->showing, b->scale);
	};

	const auto best = std::ranges::max_element(this->viewers, less);
	if (best == this->viewers.end()) return;
	this->setPreferredScale((*best)->scale);
	if ((*best)->screen) this->enterOutput((*best)->screen);
}

bool Surface::applyBuffer(wl_resource* buffer) {
#ifdef QS_SANDBOX_DMABUF
	if (auto* dmabuf = DmabufBuffer::fromResource(buffer)) {
		// The same buffer again is a redraw into it, not a new one to hold.
		const auto same = this->heldBuffer.buffer && this->heldBuffer.buffer->get() == buffer;
		if (!same) this->retireHeldBuffer();
		this->contentSerial = nextContentSerial();

		if (!same) {
			this->heldBuffer.buffer = std::make_unique<ResourceRef>();
			this->heldBuffer.buffer->set(buffer);
			this->heldBuffer.first = this->contentSerial;
		}

		if (!this->mImage.isNull()) {
			if (this->mSession) this->mSession->adjustBytes(-this->mImage.sizeInBytes());
			this->mImage = QImage();
		}

		this->mDmabuf = dmabuf->contents();
		return true;
	}
#endif

	const auto* shm = ShmBuffer::fromResource(buffer);

	if (!shm) {
		if (this->mSession) this->mSession->kick("not a buffer the shell can show");
		return false;
	}

	this->retireHeldBuffer();
	if (!this->applyShmBuffer(shm)) return false;
	this->contentSerial = nextContentSerial();

	// The copy is the shell's, so the worker can have its buffer back right away.
	wl_buffer_send_release(buffer);
	return true;
}

bool Surface::applyShmBuffer(const ShmBuffer* buffer) {
	const auto size = buffer->size();
	const auto imageFormat = buffer->format();
	const auto full = this->pending.damageAll || this->mImage.size() != size
	               || this->mImage.format() != imageFormat;

	if (full) {
		const auto bytes = static_cast<qint64>(size.width()) * size.height() * 4;
		const auto previous = this->mImage.sizeInBytes();
		this->mImage = QImage();

		if (this->mSession && !this->mSession->adjustBytes(bytes - previous)) return false;

		this->mImage = QImage(size, imageFormat);

		if (this->mImage.isNull()) {
			if (this->mSession) {
				this->mSession->adjustBytes(-bytes);
				this->mSession->kick("out of memory for surface contents");
			}

			return false;
		}
	}

	const auto rect = full
	                    ? QRect(QPoint(0, 0), size)
	                    : this->pending.damage.boundingRect().intersected(QRect(QPoint(0, 0), size));

	if (rect.isEmpty()) return true;

	// Once for each frame shown a copy comes with the commit.
	if (!this->shown && this->mSession) {
		const auto bytes = static_cast<qint64>(rect.width()) * rect.height() * 4;
		const auto cost = static_cast<int>(bytes / limits::COPIED_BYTES_PER_COMMIT)
		                + rect.height() / limits::COPIED_ROWS_PER_COMMIT;
		if (!this->mSession->countCost(cost)) return false;
	}

	this->shown = false;
	if (buffer->copyTo(this->mImage, rect)) return true;
	if (this->mSession) this->mSession->kick("the memory of a buffer is not all there");
	return false;
}

void Surface::clearContent() {
	this->retireHeldBuffer();
	this->contentSerial = nextContentSerial();
	if (this->mImage.isNull()) return;
	if (this->mSession) this->mSession->adjustBytes(-this->mImage.sizeInBytes());
	this->mImage = QImage();
}

void Surface::updateSize() {
	QSize size;

	if (this->hasContent()) {
		const auto buffer = this->bufferSize();

		if (this->destination.isValid()) {
			size = this->destination;
		} else {
			size = QSize(
			    (buffer.width() + this->scale - 1) / this->scale,
			    (buffer.height() + this->scale - 1) / this->scale
			);
		}
	}

	this->mSize = size;
}

void Surface::setPreferredScale(qreal scale) {
	scale = std::clamp(scale, 0.5, 8.0);
	// Fractional scales travel in 120ths.
	scale = std::round(scale * 120.0) / 120.0;
	if (scale == this->mPreferredScale) return;
	this->mPreferredScale = scale;
	this->sendPreferredScale();
}

void Surface::sendPreferredScale() {
	if (!this->resource()) return;

	if (this->fractionalScale) {
		this->fractionalScale->send_preferred_scale(
		    static_cast<uint32_t>(std::lround(this->mPreferredScale * 120.0))
		);
	}

	if (this->resource()->version() >= 6) {
		this->send_preferred_buffer_scale(static_cast<int32_t>(std::ceil(this->mPreferredScale)));
	}

	Compositor::instance()->scheduleFlush();
}

void Surface::sendFrameDone() {
	this->shown = true;
	if (this->frameCallbacks.isEmpty()) return;

	const auto callbacks = this->frameCallbacks;
	this->frameCallbacks.clear();
	for (auto* callback: callbacks) finishCallback(callback);
}

void Surface::finishCallback(wl_resource* callback) {
	wl_resource_set_user_data(callback, nullptr);
	wl_callback_send_done(callback, Compositor::time());
	wl_resource_destroy(callback);
	Compositor::instance()->scheduleFlush();
}

void Surface::outputBound(const Output* output, wl_resource* resource) {
	if (output->number() == this->enteredOutput) this->send_enter(resource);
}

void Surface::enterOutput(QScreen* screen) {
	if (!this->resource()) return;
	if (!screen && Compositor::instance()->knownOutput(this->enteredOutput)) return;

	auto* output = Compositor::instance()->outputFor(this->mSession, screen);
	if (!output || output->number() == this->enteredOutput) return;

	auto* client = this->resource()->client();

	// The one before may be gone with its screen, and its resources with it.
	if (auto* before = Compositor::instance()->knownOutput(this->enteredOutput)) {
		for (auto* resource: before->resourceMap().values(client)) this->send_leave(resource->handle);
	}

	this->enteredOutput = output->number();
	for (auto* resource: output->resourceMap().values(client)) this->send_enter(resource->handle);
	Compositor::instance()->scheduleFlush();
}

} // namespace qs::sandbox
