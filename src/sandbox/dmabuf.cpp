#include "dmabuf.hpp"
#include <algorithm>
#include <array>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <memory>
#include <string>
#include <string_view>
#include <utility>

#include <drm_fourcc.h>
#include <fcntl.h>
#include <qbytearray.h>
#include <qfile.h>
#include <qlatin1stringview.h>
#include <qlist.h>
#include <qlogging.h>
#include <qloggingcategory.h>
#include <qquickwindow.h>
#include <qsgrendererinterface.h>
#include <qstring.h>
#include <qtypes.h>
#include <qwayland-server-linux-dmabuf-v1.h>
#include <qwayland-server-wayland.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <unistd.h>
#include <wayland-linux-dmabuf-v1-server-protocol.h>
#include <wayland-server-core.h>
#include <wayland-server-protocol.h>
#include <wayland-util.h>

#include "../core/logcat.hpp"
#include "../wayland/buffer/manager.hpp"
#include "compositor.hpp"
#include "surface.hpp"

namespace qs::sandbox {

namespace {
QS_LOGGING_CATEGORY(logDmabuf, "quickshell.sandbox.dmabuf", QtWarningMsg);

// A worker's surfaces are small UI: single-plane RGB is all the shell takes.
bool acceptedFormat(uint32_t format) {
	return format == DRM_FORMAT_ARGB8888 || format == DRM_FORMAT_XRGB8888
	    || format == DRM_FORMAT_ABGR8888 || format == DRM_FORMAT_XBGR8888;
}

// Anything else can make the shell wait, to close it or to tell its size.
bool isDmabuf(int fd) {
	std::array<char, 16> name {};
	const auto path = "/proc/self/fd/" + std::to_string(fd);
	if (readlink(path.c_str(), name.data(), name.size() - 1) == -1) return false;
	return std::string_view(name.data()).starts_with("/dmabuf:");
}

bool formatHasAlpha(uint32_t format) {
	return format == DRM_FORMAT_ARGB8888 || format == DRM_FORMAT_ABGR8888;
}
} // namespace

DmabufContents::~DmabufContents() {
	for (auto i = 0; i != this->attributes.planeCount; i++) {
		const auto fd = this->attributes.planes.at(i).fd;
		if (fd == -1) continue;
		close(fd);
		if (this->held) this->held->fetch_sub(1);
	}
}

DmabufBuffer::DmabufBuffer(std::shared_ptr<DmabufContents> contents, wl_client* client, uint32_t id)
    : QtWaylandServer::wl_buffer(client, id, 1)
    , mContents(std::move(contents)) {}

DmabufBuffer* DmabufBuffer::fromResource(wl_resource* resource) {
	auto* res = Resource::fromResource(resource);
	return res ? dynamic_cast<DmabufBuffer*>(res->object()) : nullptr;
}

void DmabufBuffer::buffer_destroy_resource(Resource* /*resource*/) { delete this; }
void DmabufBuffer::buffer_destroy(Resource* resource) { wl_resource_destroy(resource->handle); }

DmabufParams::DmabufParams(LinuxDmabuf* dmabuf, wl_client* client, uint32_t id, int version)
    : QtWaylandServer::zwp_linux_buffer_params_v1(client, id, version)
    , dmabuf(dmabuf)
    , contents(std::make_shared<DmabufContents>()) {}

void DmabufParams::zwp_linux_buffer_params_v1_destroy_resource(Resource* /*resource*/) {
	delete this;
}

void DmabufParams::zwp_linux_buffer_params_v1_destroy(Resource* resource) {
	wl_resource_destroy(resource->handle);
}

void DmabufParams::zwp_linux_buffer_params_v1_add(
    Resource* resource,
    int32_t fd,
    uint32_t planeIndex,
    uint32_t offset,
    uint32_t stride,
    uint32_t modifierHi,
    uint32_t modifierLo
) {
	if (!isDmabuf(fd)) {
		closeForeign(fd);
		wl_resource_post_error(resource->handle, error_out_of_bounds, "not a buffer of a GPU");
		return;
	}

	// The fd is this process's from here on, whatever becomes of the request.
	const auto closeFd = [fd] { close(fd); };

	if (this->used || !this->contents) {
		closeFd();
		wl_resource_post_error(resource->handle, error_already_used, "the params were already used");
		return;
	}

	// An accepted format has one plane of pixels. A driver's modifier can add planes of its
	// own to it, for how the pixels are compressed.
	auto& planes = this->contents->attributes.planes;
	if (planeIndex >= planes.size()) {
		closeFd();
		wl_resource_post_error(resource->handle, error_plane_idx, "no such plane");
		return;
	}

	auto& plane = planes.at(planeIndex);
	if (plane.fd != -1) {
		closeFd();
		wl_resource_post_error(resource->handle, error_plane_set, "the plane was already added");
		return;
	}

	const auto modifier = (static_cast<uint64_t>(modifierHi) << 32U) | modifierLo;
	if (this->modifierSet && modifier != this->modifier) {
		closeFd();
		wl_resource_post_error(resource->handle, error_invalid_format, "planes differ in modifier");
		return;
	}

	// Each one is a file the shell keeps open, of which it has only so many.
	auto* session = ClientSession::fromClient(resource->client());
	if (!this->contents->held && session) this->contents->held = session->bufferFds();

	if (!session || !session->takesBufferFd()) {
		closeFd();
		return;
	}

	this->contents->held->fetch_add(1);
	fcntl(fd, F_SETFD, FD_CLOEXEC);
	plane = {.fd = fd, .offset = offset, .stride = stride};
	auto& count = this->contents->attributes.planeCount;
	count = std::max(count, static_cast<int>(planeIndex) + 1);
	this->modifier = modifier;
	this->modifierSet = true;
}

std::shared_ptr<DmabufContents> DmabufParams::build(
    Resource* resource,
    int32_t width,
    int32_t height,
    uint32_t format,
    uint32_t flags
) {
	if (this->used || !this->contents) {
		wl_resource_post_error(resource->handle, error_already_used, "the params were already used");
		return nullptr;
	}

	this->used = true;
	auto contents = std::move(this->contents);
	auto& attributes = contents->attributes;

	auto complete = attributes.planeCount >= 1 && this->modifierSet;
	for (auto i = 0; complete && i != attributes.planeCount; i++) {
		complete = attributes.planes.at(i).fd != -1;
	}

	if (!complete) {
		wl_resource_post_error(resource->handle, error_incomplete, "a plane is missing");
		return nullptr;
	}

	const auto validSize = width > 0 && height > 0 && width <= limits::MAX_BUFFER_AXIS
	                    && height <= limits::MAX_BUFFER_AXIS
	                    && static_cast<qint64>(width) * height <= limits::MAX_BUFFER_PIXELS;

	if (!validSize) {
		wl_resource_post_error(resource->handle, error_invalid_dimensions, "buffer size out of range");
		return nullptr;
	}

	if (flags != 0 || !this->dmabuf->supports(format, this->modifier)) {
		wl_resource_post_error(resource->handle, error_invalid_format, "format or flags not accepted");
		return nullptr;
	}

	const auto& plane = attributes.planes.at(0);
	const auto minStride = static_cast<quint64>(width) * 4;
	const auto end = static_cast<quint64>(plane.offset) + static_cast<quint64>(plane.stride) * height;

	const auto size = lseek(plane.fd, 0, SEEK_END);

	if (plane.stride < minStride || size <= 0 || std::cmp_greater(end, size)) {
		wl_resource_post_error(resource->handle, error_out_of_bounds, "plane does not fit its buffer");
		return nullptr;
	}

	// What a driver keeps in its own planes is its own to lay out, within their buffers.
	for (auto i = 1; i != attributes.planeCount; i++) {
		const auto& extra = attributes.planes.at(i);
		const auto extraSize = lseek(extra.fd, 0, SEEK_END);

		if (extraSize <= 0 || std::cmp_greater_equal(extra.offset, extraSize)) {
			wl_resource_post_error(resource->handle, error_out_of_bounds, "plane starts past its buffer");
			return nullptr;
		}
	}

	attributes.width = static_cast<uint32_t>(width);
	attributes.height = static_cast<uint32_t>(height);
	attributes.format = format;
	attributes.modifier = this->modifier;
	contents->hasAlpha = formatHasAlpha(format);
	return contents;
}

void DmabufParams::zwp_linux_buffer_params_v1_create(
    Resource* resource,
    int32_t width,
    int32_t height,
    uint32_t format,
    uint32_t flags
) {
	auto contents = this->build(resource, width, height, format, flags);
	if (!contents) return;

	auto* buffer = new DmabufBuffer(std::move(contents), resource->client(), 0);
	this->send_created(resource->handle, buffer->resource()->handle);
}

void DmabufParams::zwp_linux_buffer_params_v1_create_immed(
    Resource* resource,
    uint32_t bufferId,
    int32_t width,
    int32_t height,
    uint32_t format,
    uint32_t flags
) {
	auto contents = this->build(resource, width, height, format, flags);
	if (!contents) return;

	new DmabufBuffer(std::move(contents), resource->client(), bufferId);
}

DmabufFeedback::DmabufFeedback(LinuxDmabuf* dmabuf, wl_client* client, uint32_t id, int version)
    : QtWaylandServer::zwp_linux_dmabuf_feedback_v1(client, id, version) {
	dmabuf->sendFeedback(this->resource()->handle);
}

void DmabufFeedback::zwp_linux_dmabuf_feedback_v1_destroy_resource(Resource* /*resource*/) {
	delete this;
}

void DmabufFeedback::zwp_linux_dmabuf_feedback_v1_destroy(Resource* resource) {
	wl_resource_destroy(resource->handle);
}

LinuxDmabuf* LinuxDmabuf::create(wl_display* display, const QString& assumedNode) {
	using qs::wayland::buffer::WlBufferManager;

	// The shell samples a worker's buffers in its own scene graph, which has to be one that
	// can. The software backend is not a graphics API of the default one, so it is asked for
	// by name.
	const auto api = QQuickWindow::graphicsApi();
	const auto backend = QQuickWindow::sceneGraphBackend();
	const auto samples = (api == QSGRendererInterface::OpenGL || api == QSGRendererInterface::Vulkan)
	                  && backend != QLatin1String("software") && backend != QLatin1String("openvg");

	if (!samples) {
		qCInfo(logDmabuf) << "The shell draws without OpenGL or Vulkan, workers render on the CPU.";
		return nullptr;
	}
	auto* manager = WlBufferManager::instance();

	const auto renderNode = assumedNode.isEmpty() ? manager->renderNode() : assumedNode;
	struct stat info = {};

	// A renderer that only names a mode setting node has nothing a worker may be given.
	const auto usable = !assumedNode.isEmpty() || renderNode.contains("/renderD");

	if (!usable || stat(QFile::encodeName(renderNode).constData(), &info) != 0) {
		qCInfo(logDmabuf) << "The renderer has no render node, workers render on the CPU.";
		return nullptr;
	}

	auto* dmabuf = new LinuxDmabuf();
	dmabuf->mRenderNode = renderNode;
	dmabuf->device = info.st_rdev;

	for (const auto& format: manager->importFormats()) {
		if (!acceptedFormat(format.format)) continue;
		for (const auto modifier: format.modifiers)
			dmabuf->entries.append({.format = format.format, .modifier = modifier});

		if (format.implicit || format.modifiers.isEmpty()) {
			dmabuf->entries.append({.format = format.format, .modifier = DRM_FORMAT_MOD_INVALID});
		}
	}

	if (dmabuf->entries.isEmpty() && !assumedNode.isEmpty()) {
		for (const auto format: {DRM_FORMAT_ARGB8888, DRM_FORMAT_XRGB8888}) {
			dmabuf->entries.append({.format = format, .modifier = DRM_FORMAT_MOD_LINEAR});
			dmabuf->entries.append({.format = format, .modifier = DRM_FORMAT_MOD_INVALID});
		}
	}

	if (dmabuf->entries.isEmpty() || dmabuf->entries.size() > 4096) {
		qCInfo(logDmabuf) << "The renderer samples no dmabuf format, workers render on the CPU.";
		delete dmabuf;
		return nullptr;
	}

	const auto bytes = static_cast<size_t>(dmabuf->entries.size()) * sizeof(Entry);
	const auto fd = memfd_create("dux-qt-runtime-dmabuf-formats", MFD_CLOEXEC | MFD_ALLOW_SEALING);

	if (fd == -1 || write(fd, dmabuf->entries.constData(), bytes) != static_cast<ssize_t>(bytes)) {
		if (fd != -1) close(fd);
		delete dmabuf;
		return nullptr;
	}

	// Workers map this table, and must not be able to change it for one another.
	fcntl(fd, F_ADD_SEALS, F_SEAL_SHRINK | F_SEAL_GROW | F_SEAL_WRITE | F_SEAL_SEAL);
	dmabuf->tableFd = fd;
	dmabuf->init(display, 4);

	qCDebug(logDmabuf) << "Workers can render on" << renderNode << "with" << dmabuf->entries.size()
	                   << "format and modifier pairs.";

	return dmabuf;
}

LinuxDmabuf::~LinuxDmabuf() {
	if (this->tableFd != -1) close(this->tableFd);
}

bool LinuxDmabuf::supports(uint32_t format, uint64_t modifier) const {
	return std::ranges::any_of(this->entries, [&](const Entry& entry) {
		return entry.format == format && entry.modifier == modifier;
	});
}

void LinuxDmabuf::sendFeedback(wl_resource* feedback) const {
	const auto bytes = static_cast<uint32_t>(this->entries.size() * sizeof(Entry));
	zwp_linux_dmabuf_feedback_v1_send_format_table(feedback, this->tableFd, bytes);

	wl_array device = {};
	wl_array_init(&device);
	memcpy(wl_array_add(&device, sizeof(dev_t)), &this->device, sizeof(dev_t));
	zwp_linux_dmabuf_feedback_v1_send_main_device(feedback, &device);
	zwp_linux_dmabuf_feedback_v1_send_tranche_target_device(feedback, &device);
	wl_array_release(&device);

	wl_array indices = {};
	wl_array_init(&indices);

	for (auto i = 0; i != this->entries.size(); i++) {
		*static_cast<uint16_t*>(wl_array_add(&indices, sizeof(uint16_t))) = static_cast<uint16_t>(i);
	}

	zwp_linux_dmabuf_feedback_v1_send_tranche_formats(feedback, &indices);
	wl_array_release(&indices);

	zwp_linux_dmabuf_feedback_v1_send_tranche_flags(feedback, 0);
	zwp_linux_dmabuf_feedback_v1_send_tranche_done(feedback);
	zwp_linux_dmabuf_feedback_v1_send_done(feedback);
}

void LinuxDmabuf::zwp_linux_dmabuf_v1_bind_resource(Resource* resource) {
	// From version 4 on the formats come with the feedback.
	if (resource->version() >= 4) return;

	for (const auto& entry: this->entries) {
		if (resource->version() >= 3) {
			this->send_modifier(
			    resource->handle,
			    entry.format,
			    static_cast<uint32_t>(entry.modifier >> 32U),
			    static_cast<uint32_t>(entry.modifier & 0xffffffff)
			);
		} else if (entry.modifier == DRM_FORMAT_MOD_INVALID) {
			this->send_format(resource->handle, entry.format);
		}
	}
}

void LinuxDmabuf::zwp_linux_dmabuf_v1_destroy(Resource* resource) {
	wl_resource_destroy(resource->handle);
}

void LinuxDmabuf::zwp_linux_dmabuf_v1_create_params(Resource* resource, uint32_t paramsId) {
	new DmabufParams(this, resource->client(), paramsId, resource->version());
}

void LinuxDmabuf::zwp_linux_dmabuf_v1_get_default_feedback(Resource* resource, uint32_t id) {
	new DmabufFeedback(this, resource->client(), id, resource->version());
}

void LinuxDmabuf::zwp_linux_dmabuf_v1_get_surface_feedback(
    Resource* resource,
    uint32_t id,
    wl_resource* /*surface*/
) {
	new DmabufFeedback(this, resource->client(), id, resource->version());
}

} // namespace qs::sandbox
