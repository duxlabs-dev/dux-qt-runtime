#pragma once

#include <cstdint>

#include <qlist.h>
#include <qobject.h>
#include <qpoint.h>
#include <qpointer.h>
#include <qrect.h>
#include <qsize.h>
#include <qstring.h>
#include <qtclasshelpermacros.h>
#include <qtmetamacros.h>
#include <qwayland-server-xdg-shell.h>
#include <wayland-server-core.h>

#include "surface.hpp"

namespace qs::sandbox {

class Toplevel; // NOLINT(cppcoreguidelines-virtual-class-destructor)
class Popup;    // NOLINT(cppcoreguidelines-virtual-class-destructor)

class XdgWmBase: public QtWaylandServer::xdg_wm_base {
public:
	explicit XdgWmBase(wl_display* display);

protected:
	void xdg_wm_base_destroy(Resource* resource) override;
	void xdg_wm_base_create_positioner(Resource* resource, uint32_t id) override;
	void xdg_wm_base_get_xdg_surface(Resource* resource, uint32_t id, wl_resource* surface) override;
};

// Where a popup asks to be, in the coordinates of its parent's surface, with the
// xdg_positioner values for the edges and the adjustment.
struct PopupPlacement {
	QSize size;
	QRect anchorRect;
	uint32_t anchor = 0;
	uint32_t gravity = 0;
	uint32_t adjustment = 0;
	QPoint offset;

	[[nodiscard]] bool isComplete() const {
		return !this->size.isEmpty() && this->anchorRect.isValid();
	}
	// Where that puts the popup if nothing is in its way.
	[[nodiscard]] QRect geometry() const;
};

// NOLINTNEXTLINE(cppcoreguidelines-virtual-class-destructor)
class XdgPositioner: public QtWaylandServer::xdg_positioner {
public:
	XdgPositioner(wl_client* client, uint32_t id, int version);
	Q_DISABLE_COPY_MOVE(XdgPositioner);

	static XdgPositioner* fromResource(wl_resource* resource);
	[[nodiscard]] const PopupPlacement& placement() const { return this->mPlacement; }

protected:
	~XdgPositioner() override = default;
	void xdg_positioner_destroy_resource(Resource* resource) override;
	void xdg_positioner_destroy(Resource* resource) override;
	void xdg_positioner_set_size(Resource* resource, int32_t width, int32_t height) override;
	void xdg_positioner_set_anchor_rect(
	    Resource* resource,
	    int32_t x,
	    int32_t y,
	    int32_t width,
	    int32_t height
	) override;
	void xdg_positioner_set_anchor(Resource* resource, uint32_t anchor) override;
	void xdg_positioner_set_gravity(Resource* resource, uint32_t gravity) override;
	void xdg_positioner_set_constraint_adjustment(Resource* resource, uint32_t adjustment) override;
	void xdg_positioner_set_offset(Resource* resource, int32_t x, int32_t y) override;

private:
	PopupPlacement mPlacement;
};

// NOLINTNEXTLINE(cppcoreguidelines-virtual-class-destructor)
class XdgSurface
    : public QtWaylandServer::xdg_surface
    , public SurfaceRole {
public:
	XdgSurface(Surface* surface, wl_client* client, uint32_t id, int version);
	Q_DISABLE_COPY_MOVE(XdgSurface);

	static XdgSurface* fromResource(wl_resource* resource);
	[[nodiscard]] Surface* surface() const { return this->mSurface; }
	[[nodiscard]] Toplevel* currentToplevel() const { return this->toplevel; }
	// Sends the xdg_surface half of a configure, after the role's own event.
	void sendConfigure();
	void toplevelDestroyed() { this->toplevel = nullptr; }
	void popupDestroyed() { this->popup = nullptr; }

	bool beforeCommit(bool attachesBuffer) override;
	void afterCommit() override;
	void surfaceDestroyed() override;

protected:
	~XdgSurface() override;
	void xdg_surface_destroy_resource(Resource* resource) override;
	void xdg_surface_destroy(Resource* resource) override;
	void xdg_surface_get_toplevel(Resource* resource, uint32_t id) override;
	void xdg_surface_get_popup(
	    Resource* resource,
	    uint32_t id,
	    wl_resource* parent,
	    wl_resource* positioner
	) override;
	void xdg_surface_set_window_geometry(
	    Resource* resource,
	    int32_t x,
	    int32_t y,
	    int32_t width,
	    int32_t height
	) override;
	void xdg_surface_ack_configure(Resource* resource, uint32_t serial) override;

private:
	Surface* mSurface;
	Toplevel* toplevel = nullptr;
	Popup* popup = nullptr;
	bool configureSent = false;
	bool configured = false;
	// Sent and not yet acknowledged. A client may acknowledge any of them, not only the last.
	QList<uint32_t> pendingSerials;
};

// The popups open on one window of a worker, which whatever shows that window shows with it.
class PopupSet: public QObject {
	Q_OBJECT;

public:
	explicit PopupSet(QObject* parent = nullptr): QObject(parent) {}

	[[nodiscard]] const QList<Popup*>& list() const { return this->popups; }
	// False if the window has as many popups as it may.
	bool add(Popup* popup);
	void remove(Popup* popup) { this->popups.removeOne(popup); }
	void dismissAll() const;

	// The item showing the window that last gave it the pointer or the keyboard.
	QPointer<QObject> lastUsed;

signals:
	void added(qs::sandbox::Popup* popup);

private:
	QList<Popup*> popups;
};

// A window of a worker that goes with one of its toplevels or layer surfaces, like a menu.
// The shell shows it as a popup of its own at the place the worker asked for, next to where
// it shows the window. One that has no such window to go with is dismissed before it shows.
// NOLINTNEXTLINE(cppcoreguidelines-virtual-class-destructor, misc-multiple-inheritance)
class Popup
    : public QObject
    , public QtWaylandServer::xdg_popup {
	Q_OBJECT;

public:
	// Without a parent it can be given one until it first commits.
	Popup(
	    XdgSurface* xdgSurface,
	    PopupSet* parent,
	    bool adoptable,
	    const PopupPlacement& placement,
	    wl_client* client,
	    uint32_t id,
	    int version
	);
	Q_DISABLE_COPY_MOVE(Popup);

	static Popup* fromResource(wl_resource* resource);
	// Hangs a popup that was made without a parent on a window.
	void adopt(PopupSet* parent);

	[[nodiscard]] Surface* surface() const {
		return this->xdgSurface ? this->xdgSurface->surface() : nullptr;
	}

	[[nodiscard]] const PopupPlacement& placement() const { return this->mPlacement; }
	[[nodiscard]] bool isMapped() const { return this->mMapped; }
	[[nodiscard]] bool isDismissed() const { return this->dismissed; }
	// If the worker asked for the keyboard to go to the popup while it is open.
	// Comes after the shell was told of the popup, and before it is mapped.
	[[nodiscard]] bool wantsGrab() const { return this->mGrab; }
	// If the press it took the grab for is still the last thing the user did.
	[[nodiscard]] bool answersPress();

	void setMapped(bool mapped);
	void sendInitialConfigure();
	// Tells the worker the popup is gone from the screen.
	void dismiss();
	void xdgSurfaceDestroyed() { this->xdgSurface = nullptr; }

	// The shell's window for it, of the one item that opened it.
	QPointer<QObject> hostWindow;

signals:
	void mappedChanged();
	void grabChanged();
	void placementChanged();
	void popupDestroyed();

protected:
	~Popup() override;
	void xdg_popup_destroy_resource(Resource* resource) override;
	void xdg_popup_destroy(Resource* resource) override;
	void xdg_popup_grab(Resource* resource, wl_resource* seat, uint32_t serial) override;
	void xdg_popup_reposition(Resource* resource, wl_resource* positioner, uint32_t token) override;

private:
	void sendPlacement();

	XdgSurface* xdgSurface;
	QPointer<PopupSet> parent;
	PopupPlacement mPlacement;
	bool mMapped = false;
	bool mGrab = false;
	// Of the press the grab was given for.
	uint32_t grabSerial = 0;
	bool shownBefore = false;
	bool dismissed = false;
	bool adoptable = false;
};

// A worker window. The shell shows it in a SandboxSurface with the same name as its title.
// NOLINTNEXTLINE(cppcoreguidelines-virtual-class-destructor, misc-multiple-inheritance)
class Toplevel
    : public QObject
    , public QtWaylandServer::xdg_toplevel {
	Q_OBJECT;

public:
	Toplevel(XdgSurface* xdgSurface, wl_client* client, uint32_t id, int version);
	Q_DISABLE_COPY_MOVE(Toplevel);

	[[nodiscard]] Surface* surface() const {
		return this->xdgSurface ? this->xdgSurface->surface() : nullptr;
	}

	[[nodiscard]] const QString& title() const { return this->mTitle; }
	[[nodiscard]] bool isMapped() const { return this->mMapped; }
	// A window the worker means to stand among the user's own, as a FloatingWindow does,
	// and not one the shell shows inside of itself by its name.
	[[nodiscard]] bool isFloating() const { return this->floating; }
	// Zero on an axis the worker set no bound for.
	[[nodiscard]] QSize minimumSize() const { return this->mMinimumSize; }
	[[nodiscard]] QSize maximumSize() const { return this->mMaximumSize; }

	// The size `viewer`, an item that shows the window, wants it to have.
	void setRequestedSize(const QObject* viewer, QSize size);
	// Leaves the size to the worker again, unless another item asks for one. Does nothing if
	// the size is not from `viewer`.
	void releaseRequestedSize(const QObject* viewer);
	// Lets another item size it, if there is one that shows it and wants to. `viewer` does not.
	void offerRequestedSize(const QObject* viewer);
	[[nodiscard]] bool isSizedByOther(const QObject* viewer) const {
		return this->sizedBy && this->sizedBy != viewer;
	}

	void setActivated(bool activated);
	void sendInitialConfigure();
	void sendClose();

	[[nodiscard]] const QList<Popup*>& popups() const { return this->mPopups.list(); }
	[[nodiscard]] PopupSet* popupSet() { return &this->mPopups; }

	void setMapped(bool mapped);
	// Takes up the size bounds the worker set since its last commit.
	void commitSizeBounds();
	void xdgSurfaceDestroyed() { this->xdgSurface = nullptr; }

signals:
	void titleChanged();
	void sizeBoundsChanged();
	void mappedChanged();
	// The item that gave the window its size no longer does. Another may, right away.
	void requestedSizeReleased();
	// An item that shows the window can be seen. One that cannot gives it no size any more.
	void seen();
	void toplevelDestroyed();

protected:
	~Toplevel() override;
	void xdg_toplevel_destroy_resource(Resource* resource) override;
	void xdg_toplevel_destroy(Resource* resource) override;
	void xdg_toplevel_set_title(Resource* resource, const QString& title) override;
	void xdg_toplevel_set_app_id(Resource* resource, const QString& appId) override;
	void xdg_toplevel_set_min_size(Resource* resource, int32_t width, int32_t height) override;
	void xdg_toplevel_set_max_size(Resource* resource, int32_t width, int32_t height) override;

private:
	void sendConfigure();
	void changeRequestedSize(QSize size);

	XdgSurface* xdgSurface;
	QPointer<ClientSession> session;
	QString mTitle;
	QSize mMinimumSize = QSize(0, 0);
	QSize mMaximumSize = QSize(0, 0);
	QSize pendingMinimumSize = QSize(0, 0);
	QSize pendingMaximumSize = QSize(0, 0);
	bool floating = false;
	QSize requestedSize = QSize(0, 0);
	// Only compared, never used: the item the requested size is from.
	const QObject* sizedBy = nullptr;
	bool activated = false;
	bool mMapped = false;
	bool initialConfigureSent = false;
	PopupSet mPopups;
};

} // namespace qs::sandbox
