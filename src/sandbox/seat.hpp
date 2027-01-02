#pragma once

#include <cstdint>

#include <qlist.h>
#include <qnamespace.h>
#include <qobject.h>
#include <qpoint.h>
#include <qpointer.h>
#include <qtclasshelpermacros.h>
#include <qtmetamacros.h>
#include <qwayland-server-wayland.h>
#include <wayland-server-core.h>

namespace qs::sandbox {

class Compositor;
class HostKeyboard;
class Surface; // NOLINT(cppcoreguidelines-virtual-class-destructor)

class Pointer: public QtWaylandServer::wl_pointer {
protected:
	void pointer_set_cursor(
	    Resource* resource,
	    uint32_t serial,
	    wl_resource* surface,
	    int32_t hotspotX,
	    int32_t hotspotY
	) override;
	void pointer_release(Resource* resource) override;
};

class Keyboard: public QtWaylandServer::wl_keyboard {
public:
	explicit Keyboard(HostKeyboard* host): host(host) {}

protected:
	void keyboard_bind_resource(Resource* resource) override;
	void keyboard_release(Resource* resource) override;

private:
	HostKeyboard* host;
};

// Input goes to one surface at a time: the one under the pointer, and the one whose
// SandboxSurface has keyboard focus in the shell. A worker sees no input meant for anything else.
// NOLINTNEXTLINE(misc-multiple-inheritance)
class Seat
    : public QObject
    , public QtWaylandServer::wl_seat {
	Q_OBJECT;

public:
	explicit Seat(Compositor* compositor);
	~Seat() override = default;
	Q_DISABLE_COPY_MOVE(Seat);

	[[nodiscard]] Surface* pointerFocus() const { return this->mPointerFocus; }
	// If `serial` is of a press of a button or a key this worker was given a moment ago, and the
	// user has pressed nothing elsewhere since.
	[[nodiscard]] bool tookInput(wl_client* client, uint32_t serial) const;
	// The same, or of letting go of one, which is when a click is one.
	[[nodiscard]] bool hadInput(wl_client* client, uint32_t serial) const;
	[[nodiscard]] Surface* keyboardFocus() const { return this->mKeyboardFocus; }

	void pointerEnter(Surface* surface, QPointF position);
	void pointerLeave(Surface* surface);
	void pointerMotion(Surface* surface, QPointF position);
	void pointerButton(Surface* surface, Qt::MouseButton button, bool pressed);
	// Deltas as Qt reports them: angle in eighths of a degree, pixels where the device has them.
	// `continuous` is what a wheel does not do, as a finger does.
	void pointerAxis(
	    Surface* surface,
	    QPoint angleDelta,
	    QPoint pixelDelta,
	    bool continuous,
	    bool finished
	);

	void keyboardEnter(Surface* surface);
	void keyboardLeave(Surface* surface);
	// A Linux evdev key code. A press that `pastes` comes with the text on the user's clipboard.
	void keyboardKey(Surface* surface, uint32_t key, bool pressed, bool pastes = false);

protected:
	void seat_bind_resource(Resource* resource) override;
	void seat_get_pointer(Resource* resource, uint32_t id) override;
	void seat_get_keyboard(Resource* resource, uint32_t id) override;
	void seat_get_touch(Resource* resource, uint32_t id) override;
	void seat_release(Resource* resource) override;

private slots:
	void onPointerFocusDestroyed();
	void onKeyboardFocusDestroyed();
	void onKeymapChanged();
	void onRepeatInfoChanged();
	void onModifiersChanged();

private:
	[[nodiscard]] QList<Pointer::Resource*> pointersFor(Surface* surface) const;
	[[nodiscard]] QList<Keyboard::Resource*> keyboardsFor(Surface* surface) const;
	void sendModifiers(Surface* surface);

	Compositor* compositor;
	HostKeyboard* hostKeyboard;
	Pointer pointer;
	Keyboard keyboard;
	Surface* mPointerFocus = nullptr;
	Surface* mKeyboardFocus = nullptr;
	void noteInput(Surface* surface, uint32_t serial, bool pressed);

	struct InputSerial {
		wl_client* client;
		uint32_t serial;
		bool pressed;
		// When it was given, on the clock of Compositor::time().
		uint32_t time;
		// Of the host's last input then, 0 if it has none.
		uint32_t hostSerial;
	};

	QList<uint32_t> pressedKeys;
	// The newest presses and releases of a button or a key given to workers, newest last.
	QList<InputSerial> inputSerials;
	QPoint wheelRemainder;
};

} // namespace qs::sandbox
