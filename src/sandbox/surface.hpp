#pragma once

#include <cstdint>
#include <memory>
#include <vector>

#include <qimage.h>
#include <qlist.h>
#include <qobject.h>
#include <qpointer.h>
#include <qrect.h>
#include <qregion.h>
#include <qscreen.h>
#include <qsize.h>
#include <qtclasshelpermacros.h>
#include <qtmetamacros.h>
#include <qtypes.h>
#include <qwayland-server-fractional-scale-v1.h>
#include <qwayland-server-viewporter.h>
#include <qwayland-server-wayland.h>
#include <wayland-server-core.h>

#include "surfaceviewer.hpp"

namespace qs::sandbox {

class ClientSession;
class DmabufContents;
class ShmBuffer; // NOLINT(cppcoreguidelines-virtual-class-destructor)
class Surface;   // NOLINT(cppcoreguidelines-virtual-class-destructor)

// Calls back when a resource held across requests is destroyed.
class ResourceRef {
public:
	ResourceRef();
	~ResourceRef();
	Q_DISABLE_COPY_MOVE(ResourceRef);

	void set(wl_resource* resource);
	[[nodiscard]] wl_resource* get() const { return this->resource; }

private:
	static void onDestroyed(wl_listener* listener, void* data);

	struct Listener {
		wl_listener listener = {};
		ResourceRef* ref = nullptr;
	};

	Listener listener;
	wl_resource* resource = nullptr;
};

// These delete themselves when their resource is destroyed, so their destructors are protected.
// NOLINTNEXTLINE(cppcoreguidelines-virtual-class-destructor)
class Region: public QtWaylandServer::wl_region {
public:
	Region(ClientSession* session, wl_client* client, uint32_t id, int version);
	Q_DISABLE_COPY_MOVE(Region);

	static Region* fromResource(wl_resource* resource);
	[[nodiscard]] const QRegion& region() const { return this->mRegion; }

protected:
	~Region() override;
	void region_destroy_resource(Resource* resource) override;
	void region_destroy(Resource* resource) override;
	void region_add(Resource* resource, int32_t x, int32_t y, int32_t w, int32_t h) override;
	void region_subtract(Resource* resource, int32_t x, int32_t y, int32_t w, int32_t h) override;

private:
	QPointer<ClientSession> session;
	QRegion mRegion;
};

// What a surface is used as. Only xdg_surface exists.
class SurfaceRole {
public:
	SurfaceRole() = default;
	virtual ~SurfaceRole() = default;
	Q_DISABLE_COPY_MOVE(SurfaceRole);

	// False if the commit breaks the role's protocol; the role has posted the error.
	virtual bool beforeCommit(bool attachesBuffer) = 0;
	virtual void afterCommit() = 0;
	virtual void surfaceDestroyed() = 0;
};

// NOLINTNEXTLINE(cppcoreguidelines-virtual-class-destructor)
class Viewport: public QtWaylandServer::wp_viewport {
public:
	Viewport(Surface* surface, wl_client* client, uint32_t id, int version);
	Q_DISABLE_COPY_MOVE(Viewport);

	void surfaceDestroyed() { this->surface = nullptr; }

protected:
	~Viewport() override;
	void wp_viewport_destroy_resource(Resource* resource) override;
	void wp_viewport_destroy(Resource* resource) override;
	void wp_viewport_set_source(
	    Resource* resource,
	    wl_fixed_t x,
	    wl_fixed_t y,
	    wl_fixed_t width,
	    wl_fixed_t height
	) override;
	void wp_viewport_set_destination(Resource* resource, int32_t width, int32_t height) override;

private:
	Surface* surface;
};

class Viewporter: public QtWaylandServer::wp_viewporter {
public:
	explicit Viewporter(wl_display* display);

protected:
	void wp_viewporter_destroy(Resource* resource) override;
	void wp_viewporter_get_viewport(Resource* resource, uint32_t id, wl_resource* surface) override;
};

// NOLINTNEXTLINE(cppcoreguidelines-virtual-class-destructor)
class FractionalScale: public QtWaylandServer::wp_fractional_scale_v1 {
public:
	FractionalScale(Surface* surface, wl_client* client, uint32_t id, int version);
	Q_DISABLE_COPY_MOVE(FractionalScale);

	void surfaceDestroyed() { this->surface = nullptr; }

protected:
	~FractionalScale() override;
	void wp_fractional_scale_v1_destroy_resource(Resource* resource) override;
	void wp_fractional_scale_v1_destroy(Resource* resource) override;

private:
	Surface* surface;
};

class FractionalScaleManager: public QtWaylandServer::wp_fractional_scale_manager_v1 {
public:
	explicit FractionalScaleManager(wl_display* display);

protected:
	void wp_fractional_scale_manager_v1_destroy(Resource* resource) override;
	void wp_fractional_scale_manager_v1_get_fractional_scale(
	    Resource* resource,
	    uint32_t id,
	    wl_resource* surface
	) override;
};

// What workers see of the screens. Without a screen it is the one output most of them get,
// which carries no real monitor's name, position or size. A worker that may put windows of
// its own on the screens gets one for each of them instead, to say which it means.
class Output: public QtWaylandServer::wl_output {
public:
	explicit Output(wl_display* display, QScreen* screen = nullptr);

	// Null for an output that is not one of these, or whose screen is gone.
	static QScreen* screenOf(wl_resource* resource);
	[[nodiscard]] QScreen* screen() const { return this->mScreen; }
	// No other output has or had it.
	[[nodiscard]] quint64 number() const { return this->mNumber; }
	// Tells the workers that have it of the screen's size as it is now.
	void sendChanged();

protected:
	void output_bind_resource(Resource* resource) override;
	void output_release(Resource* resource) override;

private:
	void sendState(Resource* resource);

	QPointer<QScreen> mScreen;
	quint64 mNumber;
};

// NOLINTNEXTLINE(cppcoreguidelines-virtual-class-destructor, misc-multiple-inheritance)
class Surface
    : public QObject
    , public QtWaylandServer::wl_surface {
	Q_OBJECT;

public:
	Surface(ClientSession* session, wl_client* client, uint32_t id, int version);
	Q_DISABLE_COPY_MOVE(Surface);

	static Surface* fromResource(wl_resource* resource);

	[[nodiscard]] ClientSession* session() const { return this->mSession; }
	[[nodiscard]] SurfaceRole* role() const { return this->mRole; }
	void setRole(SurfaceRole* role) { this->mRole = role; }

	// The shell's own copy of what the worker last committed from memory. Null while nothing
	// is attached, and for a worker that renders on the GPU.
	[[nodiscard]] const QImage& image() const { return this->mImage; }
	// What a worker that renders on the GPU last committed, sampled in place. Null otherwise.
	[[nodiscard]] const std::shared_ptr<DmabufContents>& dmabuf() const { return this->mDmabuf; }
	[[nodiscard]] bool hasContent() const { return !this->mImage.isNull() || this->mDmabuf; }
	// Changes with every commit that changed what there is to show. No two surfaces have the same.
	[[nodiscard]] quint64 serial() const { return this->contentSerial; }
	// Size of the committed buffer in its own pixels.
	[[nodiscard]] QSize bufferSize() const;

	// A GPU buffer goes back to the worker once it was replaced and no viewer samples it. The
	// viewer has to last until it is removed.
	void addViewer(const SurfaceViewer* viewer) { this->viewers.append(viewer); }
	void removeViewer(const SurfaceViewer* viewer);
	// If another than `viewer` shows it on a screen.
	[[nodiscard]] bool isSeenBesides(const SurfaceViewer* viewer) const;
	// One of them is shown on another screen or at another scale, or no longer.
	void viewersChanged();
	void releaseRetired();
	// Size in the worker's logical pixels.
	[[nodiscard]] QSize size() const { return this->mSize; }
	// Null if the whole surface takes input.
	[[nodiscard]] const QRegion* inputRegion() const {
		return this->inputRegionSet ? &this->mInputRegion : nullptr;
	}

	[[nodiscard]] qreal preferredScale() const { return this->mPreferredScale; }
	void setPreferredScale(qreal scale);
	void sendPreferredScale();

	[[nodiscard]] bool hasFrameCallbacks() const { return !this->frameCallbacks.isEmpty(); }
	// Tells the worker its last frame was shown, which lets it draw the next one.
	void sendFrameDone();
	// On the output of that screen, for a worker that has one for each. Without one it stays where
	// it is, or goes on the first.
	void enterOutput(QScreen* screen = nullptr);
	// The worker only now has that output.
	void outputBound(const Output* output, wl_resource* resource);

	void setViewport(Viewport* viewport) { this->viewport = viewport; }
	[[nodiscard]] Viewport* currentViewport() const { return this->viewport; }
	void setFractionalScale(FractionalScale* scale) { this->fractionalScale = scale; }
	[[nodiscard]] FractionalScale* currentFractionalScale() const { return this->fractionalScale; }
	void setPendingDestination(QSize size) {
		this->pending.destination = size;
		this->pending.destinationSet = true;
	}

signals:
	// The content or its size changed, or the surface lost its content.
	void contentChanged();
	// The part of the surface that takes input changed.
	void inputRegionChanged();
	// A commit asked to be told when its frame is shown.
	void frameRequested();
	void surfaceDestroyed();

protected:
	~Surface() override;
	void surface_destroy_resource(Resource* resource) override;
	void surface_destroy(Resource* resource) override;
	void surface_attach(Resource* resource, wl_resource* buffer, int32_t x, int32_t y) override;
	void surface_damage(Resource* resource, int32_t x, int32_t y, int32_t w, int32_t h) override;
	void surface_frame(Resource* resource, uint32_t callback) override;
	void surface_set_opaque_region(Resource* resource, wl_resource* region) override;
	void surface_set_input_region(Resource* resource, wl_resource* region) override;
	void surface_commit(Resource* resource) override;
	void surface_set_buffer_transform(Resource* resource, int32_t transform) override;
	void surface_set_buffer_scale(Resource* resource, int32_t scale) override;
	void
	surface_damage_buffer(Resource* resource, int32_t x, int32_t y, int32_t w, int32_t h) override;
	void surface_offset(Resource* resource, int32_t x, int32_t y) override;

private:
	static void onCallbackDestroyed(wl_resource* resource);
	static void finishCallback(wl_resource* callback);
	bool applyBuffer(wl_resource* buffer);
	bool applyShmBuffer(const ShmBuffer* buffer);
	void retireHeldBuffer();
	void clearContent();
	void updateSize();

	struct Pending {
		ResourceRef buffer;
		bool attached = false;
		// In buffer pixels; full when a client damaged in surface coordinates.
		QRegion damage;
		bool damageAll = false;
		QList<wl_resource*> frameCallbacks;
		QRegion inputRegion;
		bool inputRegionSet = false;
		bool inputRegionChanged = false;
		int scale = 1;
		QSize destination;
		bool destinationSet = false;
	};

	QPointer<ClientSession> mSession;
	SurfaceRole* mRole = nullptr;
	Viewport* viewport = nullptr;
	FractionalScale* fractionalScale = nullptr;
	Pending pending;

	QImage mImage;
	std::shared_ptr<DmabufContents> mDmabuf;
	struct HeldBuffer {
		std::unique_ptr<ResourceRef> buffer;
		// The contents it was, by their serials.
		quint64 first = 0;
		quint64 last = 0;
	};

	// The wl_buffer behind mDmabuf, and the ones before it that may still be on screen.
	HeldBuffer heldBuffer;
	std::vector<HeldBuffer> retired;
	QList<const SurfaceViewer*> viewers;
	quint64 contentSerial = 0;
	// The shell showed a frame since it last copied contents.
	bool shown = false;
	QSize mSize;
	int scale = 1;
	QSize destination;
	QRegion mInputRegion;
	bool inputRegionSet = false;
	QList<wl_resource*> frameCallbacks;
	qreal mPreferredScale = 1.0;
	// The number of an output, 0 for none.
	quint64 enteredOutput = 0;
};

} // namespace qs::sandbox
