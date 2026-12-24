#include "shm.hpp"
#include <atomic>
#include <cerrno>
#include <cstddef>
#include <cstdint>
#include <memory>
#include <utility>

#include <fcntl.h>
#include <qimage.h>
#include <qrect.h>
#include <qsize.h>
#include <qtypes.h>
#include <qwayland-server-wayland.h>
#include <unistd.h>
#include <wayland-server-core.h>

#include "compositor.hpp"

namespace qs::sandbox {

ShmFile::ShmFile(int fd, qint64 size, std::shared_ptr<std::atomic<int>> held)
    : size(size)
    , fd(fd)
    , held(std::move(held)) {
	this->held->fetch_add(1);
}

ShmFile::~ShmFile() {
	close(this->fd);
	this->held->fetch_sub(1);
}

bool ShmFile::read(void* to, qint64 bytes, qint64 offset) const {
	auto* cursor = static_cast<char*>(to);

	while (bytes > 0) {
		const auto count = pread(this->fd, cursor, static_cast<size_t>(bytes), offset);
		if (count == -1 && errno == EINTR) continue;
		if (count <= 0) return false;
		cursor += count; // NOLINT(cppcoreguidelines-pro-bounds-pointer-arithmetic)
		offset += count;
		bytes -= count;
	}

	return true;
}

ShmBuffer::ShmBuffer(
    std::shared_ptr<ShmFile> file,
    const Layout& layout,
    wl_client* client,
    uint32_t id
)
    : QtWaylandServer::wl_buffer(client, id, 1)
    , file(std::move(file))
    , layout(layout) {}

ShmBuffer* ShmBuffer::fromResource(wl_resource* resource) {
	auto* res = Resource::fromResource(resource);
	return res ? dynamic_cast<ShmBuffer*>(res->object()) : nullptr;
}

void ShmBuffer::buffer_destroy_resource(Resource* /*resource*/) { delete this; }
void ShmBuffer::buffer_destroy(Resource* resource) { wl_resource_destroy(resource->handle); }

bool ShmBuffer::copyTo(QImage& image, const QRect& rect) const {
	const auto [offset, stride, size, format] = this->layout;
	const auto line = static_cast<qint64>(rect.width()) * 4;
	const auto start = offset + rect.top() * stride + static_cast<qint64>(rect.left()) * 4;

	if (line == stride && line == image.bytesPerLine()) {
		if (!this->file->read(image.scanLine(rect.top()), line * rect.height(), start)) return false;
	} else {
		for (auto y = 0; y != rect.height(); y++) {
			// NOLINTNEXTLINE(cppcoreguidelines-pro-bounds-pointer-arithmetic)
			auto* to = image.scanLine(rect.top() + y) + static_cast<qsizetype>(rect.left()) * 4;
			if (!this->file->read(to, line, start + y * stride)) return false;
		}
	}

	// A format without alpha says nothing of the byte where alpha would be, and a renderer
	// leaves anything there. The shell draws it as fully there.
	if (format == QImage::Format_RGB32) {
		for (auto y = rect.top(); y <= rect.bottom(); y++) {
			auto* bytes = image.scanLine(y);
			for (auto x = rect.left(); x <= rect.right(); x++) {
				bytes[static_cast<qsizetype>(x) * 4 + 3] = 0xff; // NOLINT
			}
		}
	}

	return true;
}

ShmPool::ShmPool(std::shared_ptr<ShmFile> file, wl_client* client, uint32_t id, int version)
    : QtWaylandServer::wl_shm_pool(client, id, version)
    , file(std::move(file)) {}

void ShmPool::shm_pool_destroy_resource(Resource* /*resource*/) { delete this; }
void ShmPool::shm_pool_destroy(Resource* resource) { wl_resource_destroy(resource->handle); }

void ShmPool::shm_pool_resize(Resource* resource, int32_t size) {
	if (size < this->file->size) {
		wl_resource_post_error(
		    resource->handle,
		    QtWaylandServer::wl_shm::error_invalid_fd,
		    "a pool cannot shrink"
		);

		return;
	}

	this->file->size = size;
}

void ShmPool::shm_pool_create_buffer(
    Resource* resource,
    uint32_t id,
    int32_t offset,
    int32_t width,
    int32_t height,
    int32_t stride,
    uint32_t format
) {
	using QtWaylandServer::wl_shm;

	auto imageFormat = QImage::Format_Invalid;
	if (format == wl_shm::format_argb8888) imageFormat = QImage::Format_ARGB32_Premultiplied;
	else if (format == wl_shm::format_xrgb8888) imageFormat = QImage::Format_RGB32;

	if (imageFormat == QImage::Format_Invalid) {
		wl_resource_post_error(
		    resource->handle,
		    wl_shm::error_invalid_format,
		    "unsupported buffer format"
		);

		return;
	}

	const auto fits = offset >= 0 && width > 0 && height > 0
	               && stride >= static_cast<qint64>(width) * 4
	               && offset + static_cast<qint64>(stride) * height <= this->file->size;

	if (!fits) {
		wl_resource_post_error(
		    resource->handle,
		    wl_shm::error_invalid_stride,
		    "the buffer does not fit its pool"
		);

		return;
	}

	const auto validSize = width <= limits::MAX_BUFFER_AXIS && height <= limits::MAX_BUFFER_AXIS
	                    && static_cast<qint64>(width) * height <= limits::MAX_BUFFER_PIXELS;

	if (!validSize) {
		auto* session = ClientSession::fromClient(resource->client());
		if (session) session->kick("buffer size out of range");
		return;
	}

	new ShmBuffer(
	    this->file,
	    {.offset = offset, .stride = stride, .size = QSize(width, height), .format = imageFormat},
	    resource->client(),
	    id
	);
}

Shm::Shm(wl_display* display): QtWaylandServer::wl_shm(display, 1) {}

void Shm::shm_bind_resource(Resource* resource) {
	this->send_format(resource->handle, format_argb8888);
	this->send_format(resource->handle, format_xrgb8888);
}

void Shm::shm_create_pool(Resource* resource, uint32_t id, int32_t fd, int32_t size) {
	auto* session = ClientSession::fromClient(resource->client());

	// Only a file in memory has seals to ask for. Reading any other could make the shell wait.
	if (!session || size <= 0 || fcntl(fd, F_GET_SEALS) == -1) {
		close(fd);
		wl_resource_post_error(resource->handle, error_invalid_fd, "not a pool the shell can read");
		return;
	}

	// Each one is a file the shell keeps open, of which it has only so many.
	if (session->bufferFds()->load() >= limits::MAX_BUFFER_FDS) {
		close(fd);
		session->kick("too many buffers");
		return;
	}

	new ShmPool(
	    std::make_shared<ShmFile>(fd, size, session->bufferFds()),
	    resource->client(),
	    id,
	    resource->version()
	);
}

} // namespace qs::sandbox
