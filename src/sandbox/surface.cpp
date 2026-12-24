#include "surface.hpp"
#include <algorithm>
#include <cmath>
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

namespace qs::sandbox {

namespace {
// Coordinates a client may send for a rect, wide enough for the largest buffer.
constexpr int COORD_LIMIT = 1024 * 1024;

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
    , mScreen(screen) {}

QScreen* Output::screenOf(wl_resource* resource) {
	if (!resource) return nullptr;
	auto* object = QtWaylandServer::wl_output::Resource::fromResource(resource);
	if (!object || !object->output_object) return nullptr;
	return static_cast<Output*>(object->output_object)->mScreen; // NOLINT
}

void Output::output_bind_resource(Resource* resource) { this->sendState(resource); }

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
	if (this->pending.damage.rectCount() > limits::MAX_REGION_RECTS) this->pending.damageAll = true;
}

void Surface::onCallbackDestroyed(wl_resource* resource) {
	auto* surface = static_cast<Surface*>(wl_resource_get_user_data(resource));
	if (!surface) return;
	surface->frameCallbacks.removeOne(resource);
	surface->pending.frameCallbacks.removeOne(resource);
}

void Surface::surface_frame(Resource* resource, uint32_t callback) {
	if (this->frameCallbacks.size() + this->pending.frameCallbacks.size()
	    >= limits::MAX_FRAME_CALLBACKS)
	{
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
	if (!this->heldBuffer) return;

	this->retired.push_back(std::move(this->heldBuffer));
	// Nothing may be drawing, with the surface hidden; a worker that commits anyway gets its
	// buffers back instead of piling them up here.
	if (this->viewers == 0 || this->retired.size() > 3) this->releaseRetired();
}

void Surface::releaseRetired() {
	if (this->retired.empty()) return;

	for (const auto& ref: this->retired) {
		if (auto* buffer = ref->get()) wl_buffer_send_release(buffer);
	}

	this->retired.clear();
	Compositor::instance()->scheduleFlush();
}

void Surface::removeViewer() {
	if (--this->viewers == 0) this->releaseRetired();
}

bool Surface::applyBuffer(wl_resource* buffer) {
#ifdef QS_SANDBOX_DMABUF
	if (auto* dmabuf = DmabufBuffer::fromResource(buffer)) {
		// The same buffer again is a redraw into it, not a new one to hold.
		if (!this->heldBuffer || this->heldBuffer->get() != buffer) {
			this->retireHeldBuffer();
			this->heldBuffer = std::make_unique<ResourceRef>();
			this->heldBuffer->set(buffer);
		}

		if (!this->mImage.isNull()) {
			if (this->mSession) this->mSession->adjustBytes(-this->mImage.sizeInBytes());
			this->mImage = QImage();
		}

		this->mDmabuf = dmabuf->contents();
		this->contentSerial++;
		return true;
	}
#endif

	this->retireHeldBuffer();
	if (!this->applyShmBuffer(buffer)) return false;
	this->contentSerial++;
	return true;
}

bool Surface::applyShmBuffer(wl_resource* buffer) {
	auto* shm = wl_shm_buffer_get(buffer);

	if (!shm) {
		if (this->mSession) this->mSession->kick("not a buffer the shell can show");
		return false;
	}

	const auto width = wl_shm_buffer_get_width(shm);
	const auto height = wl_shm_buffer_get_height(shm);
	const auto stride = wl_shm_buffer_get_stride(shm);
	const auto format = wl_shm_buffer_get_format(shm);

	const auto validSize = width > 0 && height > 0 && width <= limits::MAX_BUFFER_AXIS
	                    && height <= limits::MAX_BUFFER_AXIS
	                    && static_cast<qint64>(width) * height <= limits::MAX_BUFFER_PIXELS
	                    && stride >= width * 4;

	if (!validSize) {
		if (this->mSession) this->mSession->kick("buffer size out of range");
		return false;
	}

	auto imageFormat = QImage::Format_Invalid;
	if (format == WL_SHM_FORMAT_ARGB8888) {
		imageFormat = QImage::Format_ARGB32_Premultiplied;
	} else if (format == WL_SHM_FORMAT_XRGB8888) {
		imageFormat = QImage::Format_RGB32;
	} else {
		if (this->mSession) this->mSession->kick("unsupported buffer format");
		return false;
	}

	const auto opaque = format == WL_SHM_FORMAT_XRGB8888;
	const auto size = QSize(width, height);
	const auto full = this->pending.damageAll || this->mImage.size() != size
	               || this->mImage.format() != imageFormat;

	if (full) {
		const auto bytes = static_cast<qint64>(width) * height * 4;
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

	if (!rect.isEmpty()) {
		// The worker can truncate the pool under us; libwayland turns the fault into zeros and
		// a protocol error.
		wl_shm_buffer_begin_access(shm);

		const auto* source = static_cast<const uchar*>(wl_shm_buffer_get_data(shm));
		const auto lineBytes = static_cast<size_t>(rect.width()) * 4;

		for (auto y = rect.top(); y <= rect.bottom(); y++) {
			// NOLINTBEGIN(cppcoreguidelines-pro-bounds-pointer-arithmetic)
			const auto* from =
			    source + static_cast<qsizetype>(y) * stride + static_cast<qsizetype>(rect.left()) * 4;
			auto* to = this->mImage.scanLine(y) + static_cast<qsizetype>(rect.left()) * 4;
			// NOLINTEND(cppcoreguidelines-pro-bounds-pointer-arithmetic)
			memcpy(to, from, lineBytes);

			// A format without alpha says nothing of the byte where alpha would be, and a
			// renderer leaves anything there. The shell draws it as fully there.
			if (opaque) {
				for (auto* byte = to + 3; byte < to + lineBytes; byte += 4) *byte = 0xff; // NOLINT
			}
		}

		wl_shm_buffer_end_access(shm);
	}

	// The copy is the shell's, so the worker can have its buffer back right away.
	wl_buffer_send_release(buffer);
	return true;
}

void Surface::clearContent() {
	this->retireHeldBuffer();
	this->contentSerial++;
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
	if (this->frameCallbacks.isEmpty()) return;

	const auto callbacks = this->frameCallbacks;
	this->frameCallbacks.clear();
	const auto time = Compositor::time();

	for (auto* callback: callbacks) {
		wl_resource_set_user_data(callback, nullptr);
		wl_callback_send_done(callback, time);
		wl_resource_destroy(callback);
	}

	Compositor::instance()->scheduleFlush();
}

void Surface::enterOutput(QScreen* screen) {
	if (!this->resource()) return;

	auto* output = Compositor::instance()->outputFor(this->mSession, screen);
	if (!output || output == this->enteredOutput) return;

	auto* client = this->resource()->client();

	// The one before may be gone with its screen, and its resources with it.
	if (auto* before = Compositor::instance()->knownOutput(this->enteredOutput)) {
		for (auto* resource: before->resourceMap().values(client)) this->send_leave(resource->handle);
	}

	this->enteredOutput = output;
	for (auto* resource: output->resourceMap().values(client)) this->send_enter(resource->handle);
}

} // namespace qs::sandbox
