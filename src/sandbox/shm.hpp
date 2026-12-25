#pragma once

#include <atomic>
#include <cstdint>
#include <memory>

#include <qimage.h>
#include <qrect.h>
#include <qsize.h>
#include <qtclasshelpermacros.h>
#include <qtypes.h>
#include <qwayland-server-wayland.h>
#include <wayland-server-core.h>

namespace qs::sandbox {

// The file behind a worker's memory pool, which lasts as long as any buffer of it. It is read
// and never mapped: a worker could cut a mapped file short under the shell, and reading a page
// of one that was never written makes the kernel allocate it.
class ShmFile {
public:
	ShmFile(int fd, qint64 size, std::shared_ptr<std::atomic<int>> held);
	~ShmFile();
	Q_DISABLE_COPY_MOVE(ShmFile);

	// False if the file ends before that.
	[[nodiscard]] bool read(void* to, qint64 bytes, qint64 offset) const;

	// What the worker says its size is.
	qint64 size;

private:
	int fd;
	// How many files of buffers the shell holds for the worker this is from.
	std::shared_ptr<std::atomic<int>> held;
};

// These delete themselves when their resource is destroyed, so their destructors are protected.
// NOLINTNEXTLINE(cppcoreguidelines-virtual-class-destructor)
class ShmBuffer: public QtWaylandServer::wl_buffer {
public:
	struct Layout {
		qint64 offset = 0;
		qint64 stride = 0;
		QSize size;
		QImage::Format format = QImage::Format_Invalid;
	};

	ShmBuffer(std::shared_ptr<ShmFile> file, const Layout& layout, wl_client* client, uint32_t id);
	Q_DISABLE_COPY_MOVE(ShmBuffer);

	// Null for a buffer that is not one of these.
	static ShmBuffer* fromResource(wl_resource* resource);
	[[nodiscard]] QSize size() const { return this->layout.size; }
	[[nodiscard]] QImage::Format format() const { return this->layout.format; }
	// Copies that part to the same place of an image of the same size and format. False if the
	// memory is not all there.
	[[nodiscard]] bool copyTo(QImage& image, const QRect& rect) const;

protected:
	~ShmBuffer() override = default;
	void buffer_destroy_resource(Resource* resource) override;
	void buffer_destroy(Resource* resource) override;

private:
	std::shared_ptr<ShmFile> file;
	Layout layout;
};

// NOLINTNEXTLINE(cppcoreguidelines-virtual-class-destructor)
class ShmPool: public QtWaylandServer::wl_shm_pool {
public:
	ShmPool(std::shared_ptr<ShmFile> file, wl_client* client, uint32_t id, int version);
	Q_DISABLE_COPY_MOVE(ShmPool);

protected:
	~ShmPool() override = default;
	void shm_pool_destroy_resource(Resource* resource) override;
	void shm_pool_destroy(Resource* resource) override;
	void shm_pool_resize(Resource* resource, int32_t size) override;
	void shm_pool_create_buffer(
	    Resource* resource,
	    uint32_t id,
	    int32_t offset,
	    int32_t width,
	    int32_t height,
	    int32_t stride,
	    uint32_t format
	) override;

private:
	std::shared_ptr<ShmFile> file;
};

// Shared memory for workers that render on the CPU.
class Shm: public QtWaylandServer::wl_shm {
public:
	explicit Shm(wl_display* display);

protected:
	void shm_bind_resource(Resource* resource) override;
	void shm_create_pool(Resource* resource, uint32_t id, int32_t fd, int32_t size) override;
};

} // namespace qs::sandbox
