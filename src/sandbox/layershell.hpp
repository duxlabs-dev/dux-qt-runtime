#pragma once

#include <cstdint>

#include <qlist.h>
#include <qmargins.h>
#include <qobject.h>
#include <qpointer.h>
#include <qscreen.h>
#include <qsize.h>
#include <qstring.h>
#include <qtclasshelpermacros.h>
#include <qtmetamacros.h>
#include <qwayland-server-wlr-layer-shell-unstable-v1.h>
#include <wayland-server-core.h>

#include "surface.hpp"
#include "xdgshell.hpp"

namespace qs::sandbox {

class ClientSession;

// What a worker asks of a window of its own on the screen, in the protocol's values.
struct LayerState {
	// Zero on an axis that is held between two anchors.
	QSize size = QSize(0, 0);
	uint32_t anchor = 0;
	int32_t exclusiveZone = 0;
	QMargins margins;
	uint32_t keyboard = 0;
	uint32_t layer = 0;

	[[nodiscard]] bool operator==(const LayerState& other) const = default;
};

// Offered only to workers the shell lets have windows of their own.
class LayerShell: public QtWaylandServer::zwlr_layer_shell_v1 {
public:
	explicit LayerShell(wl_display* display);

	static const wl_interface* interface() {
		return QtWaylandServer::zwlr_layer_shell_v1::interface();
	}

protected:
	void zwlr_layer_shell_v1_get_layer_surface(
	    Resource* resource,
	    uint32_t id,
	    wl_resource* surface,
	    wl_resource* output,
	    uint32_t layer,
	    const QString& ns
	) override;
	void zwlr_layer_shell_v1_destroy(Resource* resource) override;
};

// A window a worker puts on the screen itself, as a panel or an overlay. The shell shows it
// in a layer of its own with the worker's surface in it, and tells the worker the size that
// window got. A worker has a few of these at most; one over the count is closed unseen.
// NOLINTNEXTLINE(cppcoreguidelines-virtual-class-destructor, misc-multiple-inheritance)
class LayerSurface
    : public QObject
    , public QtWaylandServer::zwlr_layer_surface_v1
    , public SurfaceRole {
	Q_OBJECT;

public:
	LayerSurface(
	    Surface* surface,
	    QScreen* screen,
	    uint32_t layer,
	    QString ns,
	    wl_client* client,
	    uint32_t id,
	    int version
	);
	Q_DISABLE_COPY_MOVE(LayerSurface);

	[[nodiscard]] Surface* surface() const { return this->mSurface; }
	// Null for the shell to pick one.
	[[nodiscard]] QScreen* screen() const { return this->mScreen; }
	[[nodiscard]] const QString& ns() const { return this->mNamespace; }
	[[nodiscard]] const LayerState& state() const { return this->current; }
	[[nodiscard]] bool isMapped() const { return this->mMapped; }
	[[nodiscard]] bool isClosed() const { return this->closed; }
	[[nodiscard]] PopupSet* popupSet() { return &this->mPopups; }

	// Tells the worker the size the shell's window for it has.
	void configure(QSize size);
	// The shell's window is gone or will not be made. The worker is told once.
	void close();

	bool beforeCommit(bool attachesBuffer) override;
	void afterCommit() override;
	void surfaceDestroyed() override;

signals:
	// What the worker asks for changed.
	void stateChanged();
	void mappedChanged();
	// The worker was told the window is gone.
	void layerClosed();
	void layerSurfaceDestroyed();

protected:
	~LayerSurface() override;
	void zwlr_layer_surface_v1_destroy_resource(Resource* resource) override;
	void zwlr_layer_surface_v1_destroy(Resource* resource) override;
	void zwlr_layer_surface_v1_set_size(Resource* resource, uint32_t width, uint32_t height) override;
	void zwlr_layer_surface_v1_set_anchor(Resource* resource, uint32_t anchor) override;
	void zwlr_layer_surface_v1_set_exclusive_zone(Resource* resource, int32_t zone) override;
	void zwlr_layer_surface_v1_set_margin(
	    Resource* resource,
	    int32_t top,
	    int32_t right,
	    int32_t bottom,
	    int32_t left
	) override;
	void
	zwlr_layer_surface_v1_set_keyboard_interactivity(Resource* resource, uint32_t keyboard) override;
	void zwlr_layer_surface_v1_get_popup(Resource* resource, wl_resource* popup) override;
	void zwlr_layer_surface_v1_ack_configure(Resource* resource, uint32_t serial) override;
	void zwlr_layer_surface_v1_set_layer(Resource* resource, uint32_t layer) override;
	void zwlr_layer_surface_v1_set_exclusive_edge(Resource* resource, uint32_t edge) override;

private:
	void setMapped(bool mapped);

	Surface* mSurface;
	QPointer<ClientSession> session;
	QPointer<QScreen> mScreen;
	// False if it asked for a screen that is no longer there.
	bool screenGiven = false;
	QString mNamespace;
	LayerState pending;
	LayerState current;
	PopupSet mPopups;
	// Sent and not yet acknowledged.
	QList<uint32_t> pendingSerials;
	QSize configuredSize;
	bool configureSent = false;
	bool configured = false;
	// The shell knows of it, and it waits to be told its size.
	bool announced = false;
	bool mMapped = false;
	bool closed = false;
};

} // namespace qs::sandbox
