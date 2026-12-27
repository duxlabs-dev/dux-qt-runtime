#pragma once

#include <atomic>
#include <cstdint>
#include <memory>

#include <qlist.h>
#include <qstring.h>
#include <qtclasshelpermacros.h>
#include <qwayland-server-linux-dmabuf-v1.h>
#include <qwayland-server-wayland.h>
#include <sys/types.h>
#include <wayland-server-core.h>

#include "../wayland/buffer/manager.hpp"

namespace qs::sandbox {

class ClientSession;

// The planes of one buffer a worker rendered on the GPU. The scene graph can hold on to it
// after the worker has destroyed its wl_buffer.
class DmabufContents {
public:
	DmabufContents() = default;
	~DmabufContents();
	Q_DISABLE_COPY_MOVE(DmabufContents);

	qs::wayland::buffer::ForeignDmabuf attributes;
	bool hasAlpha = false;
	// How many such files the shell holds for the worker this is from, this one's included.
	std::shared_ptr<std::atomic<int>> held;
};

// These delete themselves when their resource is destroyed, so their destructors are protected.
// NOLINTNEXTLINE(cppcoreguidelines-virtual-class-destructor)
class DmabufBuffer: public QtWaylandServer::wl_buffer {
public:
	DmabufBuffer(std::shared_ptr<DmabufContents> contents, wl_client* client, uint32_t id);
	Q_DISABLE_COPY_MOVE(DmabufBuffer);

	// Null for a buffer that is not one of these, a wl_shm buffer for one.
	static DmabufBuffer* fromResource(wl_resource* resource);
	[[nodiscard]] const std::shared_ptr<DmabufContents>& contents() const { return this->mContents; }

protected:
	~DmabufBuffer() override = default;
	void buffer_destroy_resource(Resource* resource) override;
	void buffer_destroy(Resource* resource) override;

private:
	std::shared_ptr<DmabufContents> mContents;
};

class LinuxDmabuf;

// NOLINTNEXTLINE(cppcoreguidelines-virtual-class-destructor)
class DmabufParams: public QtWaylandServer::zwp_linux_buffer_params_v1 {
public:
	DmabufParams(LinuxDmabuf* dmabuf, wl_client* client, uint32_t id, int version);
	Q_DISABLE_COPY_MOVE(DmabufParams);

protected:
	~DmabufParams() override = default;
	void zwp_linux_buffer_params_v1_destroy_resource(Resource* resource) override;
	void zwp_linux_buffer_params_v1_destroy(Resource* resource) override;
	void zwp_linux_buffer_params_v1_add(
	    Resource* resource,
	    int32_t fd,
	    uint32_t planeIndex,
	    uint32_t offset,
	    uint32_t stride,
	    uint32_t modifierHi,
	    uint32_t modifierLo
	) override;
	void zwp_linux_buffer_params_v1_create(
	    Resource* resource,
	    int32_t width,
	    int32_t height,
	    uint32_t format,
	    uint32_t flags
	) override;
	void zwp_linux_buffer_params_v1_create_immed(
	    Resource* resource,
	    uint32_t bufferId,
	    int32_t width,
	    int32_t height,
	    uint32_t format,
	    uint32_t flags
	) override;

private:
	// Null if what was given does not describe a buffer the shell would sample. With
	// protocolError a broken request is the client's error, otherwise only a failure.
	std::shared_ptr<DmabufContents>
	build(Resource* resource, int32_t width, int32_t height, uint32_t format, uint32_t flags);

	LinuxDmabuf* dmabuf;
	std::shared_ptr<DmabufContents> contents;
	uint64_t modifier = 0;
	bool modifierSet = false;
	bool used = false;
};

// NOLINTNEXTLINE(cppcoreguidelines-virtual-class-destructor)
class DmabufFeedback: public QtWaylandServer::zwp_linux_dmabuf_feedback_v1 {
public:
	DmabufFeedback(LinuxDmabuf* dmabuf, wl_client* client, uint32_t id, int version);
	Q_DISABLE_COPY_MOVE(DmabufFeedback);

protected:
	~DmabufFeedback() override = default;
	void zwp_linux_dmabuf_feedback_v1_destroy_resource(Resource* resource) override;
	void zwp_linux_dmabuf_feedback_v1_destroy(Resource* resource) override;
};

// linux-dmabuf for workers that render on the GPU: they hand the shell buffers it samples in
// place, on the device the shell itself draws with.
class LinuxDmabuf: public QtWaylandServer::zwp_linux_dmabuf_v1 {
public:
	~LinuxDmabuf() override;
	Q_DISABLE_COPY_MOVE(LinuxDmabuf);

	// Null if the shell's renderer cannot sample dmabufs, or has no render node to share.
	// With assumedNode the node is taken as given and plain RGB without a modifier is assumed
	// to be sampleable: for trying this out on a renderer that names no device of its own.
	static LinuxDmabuf* create(wl_display* display, const QString& assumedNode = QString());

	[[nodiscard]] const QString& renderNode() const { return this->mRenderNode; }
	[[nodiscard]] bool supports(uint32_t format, uint64_t modifier) const;
	void sendFeedback(wl_resource* feedback) const;

protected:
	void zwp_linux_dmabuf_v1_bind_resource(Resource* resource) override;
	void zwp_linux_dmabuf_v1_destroy(Resource* resource) override;
	void zwp_linux_dmabuf_v1_create_params(Resource* resource, uint32_t paramsId) override;
	void zwp_linux_dmabuf_v1_get_default_feedback(Resource* resource, uint32_t id) override;
	void zwp_linux_dmabuf_v1_get_surface_feedback(
	    Resource* resource,
	    uint32_t id,
	    wl_resource* surface
	) override;

private:
	struct Entry {
		uint32_t format = 0;
		uint32_t padding = 0;
		uint64_t modifier = 0;
	};

	LinuxDmabuf() = default;

	QString mRenderNode;
	dev_t device = 0;
	QList<Entry> entries;
	int tableFd = -1;
};

} // namespace qs::sandbox
