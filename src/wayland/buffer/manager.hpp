#pragma once

#include <array>
#include <cstdint>
#include <memory>

#include <qhash.h>
#include <qlist.h>
#include <qmatrix4x4.h>
#include <qobject.h>
#include <qstring.h>
#include <qtclasshelpermacros.h>
#include <qtmetamacros.h>
#include <qvariant.h>
#include <rhi/qrhi.h>
#include <sys/types.h>
#include <wayland-client-protocol.h>
#include <wayland-client.h>

#include "../../core/stacklist.hpp"

class QQuickWindow;

namespace qs::wayland::buffer {

class WlBufferManagerPrivate;
class WlBufferQSGTexture;

struct WlBufferTransform {
	enum Transform : uint8_t {
		Normal0 = 0,
		Normal90 = 1,
		Normal180 = 2,
		Normal270 = 3,
		Flipped0 = 4,
		Flipped90 = 5,
		Flipped180 = 6,
		Flipped270 = 7,
	} transform = Normal0;

	WlBufferTransform() = default;
	WlBufferTransform(uint8_t transform): transform(static_cast<Transform>(transform)) {}

	[[nodiscard]] int degrees() const { return 90 * (this->transform & 0b11111011); }
	[[nodiscard]] bool flip() const { return this->transform & 0b00000100; }
	[[nodiscard]] bool flipSize() const { return this->transform & 0b00000001; }

	void apply(QMatrix4x4& matrix) const {
		matrix.rotate(this->flip() ? 180 : 0, 0, 1, 0);
		matrix.rotate(static_cast<float>(this->degrees()), 0, 0, 1);
	}
};

struct WlBufferRequest {
	uint32_t width = 0;
	uint32_t height = 0;

	struct DmaFormat {
		DmaFormat() = default;
		DmaFormat(uint32_t format): format(format) {}
		void pushMod(uint64_t mod);
		[[nodiscard]] bool modsDefined() const;

		uint32_t format = 0;
		StackList<uint64_t, 10> modifiers;
		bool implicit = false;
	};

	struct {
		StackList<uint32_t, 1> formats;
	} shm;

	struct {
		dev_t device = 0;
		StackList<DmaFormat, 1> formats;
		// The renderer draws into the buffer instead of sampling it.
		bool renderTarget = false;
	} dmabuf;

	void reset();
};

// A dmabuf another process made, as linux-dmabuf describes one. The fds stay the caller's.
struct ForeignDmabuf {
	struct Plane {
		int fd = -1;
		uint32_t offset = 0;
		uint32_t stride = 0;
	};

	uint32_t width = 0;
	uint32_t height = 0;
	uint32_t format = 0;
	uint64_t modifier = 0;
	int planeCount = 0;
	std::array<Plane, 4> planes;
};

// A format the renderer can sample a dmabuf of.
struct WlBufferImportFormat {
	uint32_t format = 0;
	QList<uint64_t> modifiers;
	// Also usable without naming a modifier.
	bool implicit = false;
};

class WlBuffer {
public:
	virtual ~WlBuffer() = default;
	Q_DISABLE_COPY_MOVE(WlBuffer);

	[[nodiscard]] virtual wl_buffer* buffer() const = 0;
	[[nodiscard]] virtual QSize size() const = 0;
	[[nodiscard]] virtual bool isCompatible(const WlBufferRequest& request) const = 0;
	[[nodiscard]] operator bool() const { return this->buffer(); }

	// Must be called from render thread.
	[[nodiscard]] virtual WlBufferQSGTexture* createQsgTexture(QQuickWindow* window) const = 0;
	// Returns a pollable fd, owned by the caller, that reads once the GPU has drawn the frame
	// rendered into the buffer, or -1 when there is nothing left to wait for. Blocks if no sync
	// file can be exported. Must be called from render thread, after the frame ends.
	[[nodiscard]] virtual int createRenderFence(QRhi* rhi) const {
		rhi->finish();
		return -1;
	}

	WlBufferTransform transform;

protected:
	explicit WlBuffer() = default;
};

class WlBufferSwapchain {
public:
	[[nodiscard]] WlBuffer*
	createBackbuffer(const WlBufferRequest& request, bool* newBuffer = nullptr);

	void swapBuffers() { this->presentSecondBuffer = !this->presentSecondBuffer; }

	[[nodiscard]] WlBuffer* backbuffer() const {
		return this->presentSecondBuffer ? this->buffer1.get() : this->buffer2.get();
	}

	[[nodiscard]] WlBuffer* frontbuffer() const {
		return this->presentSecondBuffer ? this->buffer2.get() : this->buffer1.get();
	}

private:
	std::unique_ptr<WlBuffer> buffer1;
	std::unique_ptr<WlBuffer> buffer2;
	bool presentSecondBuffer = false;

	friend class WlBufferQSGDisplayNode;
};

class WlBufferManager: public QObject {
	Q_OBJECT;

public:
	~WlBufferManager() override;
	Q_DISABLE_COPY_MOVE(WlBufferManager);

	static WlBufferManager* instance();

	void initWindow(QQuickWindow* window);
	// True when render formats work, or cannot be known before a window exists.
	[[nodiscard]] bool initWithoutWindow();
	[[nodiscard]] bool isReady() const;
	[[nodiscard]] WlBuffer* createBuffer(const WlBufferRequest& request);

	// What the renderer can sample. Empty until render formats are known, and if it has none.
	[[nodiscard]] QList<WlBufferImportFormat> importFormats() const;
	// Path of the DRM render node the renderer draws with, empty if it has none.
	[[nodiscard]] QString renderNode() const;
	// Wraps a dmabuf from a process that is not trusted, for sampling only. Copies the fds.
	// Its createQsgTexture() returns null instead of aborting when the renderer refuses it.
	[[nodiscard]] static WlBuffer* wrapForeignDmabuf(const ForeignDmabuf& dmabuf, bool hasAlpha);

signals:
	void ready();

private:
	explicit WlBufferManager();

	WlBufferManagerPrivate* p;
};

} // namespace qs::wayland::buffer
