#include "seat.hpp"
#include <algorithm>
#include <cstdint>

#include <qbytearray.h>
#include <qlist.h>
#include <qnamespace.h>
#include <qobject.h>
#include <qpoint.h>
#include <qstring.h>
#include <qwayland-server-wayland.h>
#include <ranges>
#include <wayland-server-core.h>
#include <wayland-server-protocol.h>
#include <wayland-util.h>

#include "clipboard.hpp"
#include "compositor.hpp"
#include "hostkeyboard.hpp"
#include "surface.hpp"

namespace qs::sandbox {

namespace {
// linux/input-event-codes.h
constexpr uint32_t BTN_LEFT = 0x110;
constexpr uint32_t BTN_RIGHT = 0x111;
constexpr uint32_t BTN_MIDDLE = 0x112;
constexpr uint32_t BTN_SIDE = 0x113;
constexpr uint32_t BTN_EXTRA = 0x114;

// Distance one wheel notch scrolls, as libinput reports it.
constexpr double WHEEL_NOTCH = 15.0;

// Milliseconds a press stays something a worker can answer with a popup that takes input.
constexpr uint32_t INPUT_SERIAL_LIFETIME = 5000;

uint32_t buttonCode(Qt::MouseButton button) {
	switch (button) {
	case Qt::LeftButton: return BTN_LEFT;
	case Qt::RightButton: return BTN_RIGHT;
	case Qt::MiddleButton: return BTN_MIDDLE;
	case Qt::BackButton: return BTN_SIDE;
	case Qt::ForwardButton: return BTN_EXTRA;
	default: return 0;
	}
}
} // namespace

void Pointer::pointer_set_cursor(
    Resource* /*resource*/,
    uint32_t /*serial*/,
    wl_resource* /*surface*/,
    int32_t /*hotspotX*/,
    int32_t /*hotspotY*/
) {}

void Pointer::pointer_release(Resource* resource) { wl_resource_destroy(resource->handle); }

void Keyboard::keyboard_bind_resource(Resource* resource) {
	if (this->host->keymapFd() != -1) {
		this->send_keymap(
		    resource->handle,
		    keymap_format_xkb_v1,
		    this->host->keymapFd(),
		    this->host->keymapSize()
		);
	}

	if (resource->version() >= 4) {
		this->send_repeat_info(resource->handle, this->host->repeatRate(), this->host->repeatDelay());
	}
}

void Keyboard::keyboard_release(Resource* resource) { wl_resource_destroy(resource->handle); }

Seat::Seat(Compositor* compositor)
    : QObject(compositor)
    , compositor(compositor)
    , hostKeyboard(new HostKeyboard(this))
    , keyboard(this->hostKeyboard) {
	this->init(compositor->display(), std::min(8, interfaceVersion()));

	QObject::connect(this->hostKeyboard, &HostKeyboard::keymapChanged, this, &Seat::onKeymapChanged);

	QObject::connect(
	    this->hostKeyboard,
	    &HostKeyboard::repeatInfoChanged,
	    this,
	    &Seat::onRepeatInfoChanged
	);

	QObject::connect(
	    this->hostKeyboard,
	    &HostKeyboard::modifiersChanged,
	    this,
	    &Seat::onModifiersChanged
	);
}

void Seat::seat_bind_resource(Resource* resource) {
	this->send_capabilities(resource->handle, capability_pointer | capability_keyboard);
	if (resource->version() >= 2) this->send_name(resource->handle, QStringLiteral("sandbox"));
}

void Seat::seat_get_pointer(Resource* resource, uint32_t id) {
	this->pointer.add(resource->client(), id, resource->version());
}

void Seat::seat_get_keyboard(Resource* resource, uint32_t id) {
	this->hostKeyboard->refresh();
	this->keyboard.add(resource->client(), id, resource->version());
}

void Seat::seat_get_touch(Resource* resource, uint32_t /*id*/) {
	wl_resource_post_error(
	    resource->handle,
	    error_missing_capability,
	    "the seat has no touch device"
	);
}

void Seat::seat_release(Resource* resource) { wl_resource_destroy(resource->handle); }

QList<Pointer::Resource*> Seat::pointersFor(Surface* surface) const {
	if (!surface || !surface->resource()) return {};
	return this->pointer.resourceMap().values(surface->resource()->client());
}

QList<Keyboard::Resource*> Seat::keyboardsFor(Surface* surface) const {
	if (!surface || !surface->resource()) return {};
	return this->keyboard.resourceMap().values(surface->resource()->client());
}

void Seat::noteInput(Surface* surface, uint32_t serial, bool pressed) {
	this->inputSerials.append({
	    .client = surface->resource()->client(),
	    .serial = serial,
	    .pressed = pressed,
	    .time = Compositor::time(),
	    .hostSerial = HostKeyboard::lastInputSerial(),
	});

	if (this->inputSerials.size() > 32) this->inputSerials.removeFirst();
}

bool Seat::tookInput(wl_client* client, uint32_t serial) const {
	const auto pressed = std::ranges::any_of(this->inputSerials, [&](const InputSerial& input) {
		return input.pressed && input.client == client && input.serial == serial;
	});

	if (!pressed || !this->hadInput(client, serial)) return false;

	// The shell's own popup would take the grab with the newest input, whoever that was for.
	for (const auto& input: this->inputSerials | std::views::reverse) {
		if (input.client == client) return input.hostSerial == HostKeyboard::lastInputSerial();
	}

	return false;
}

bool Seat::hadInput(wl_client* client, uint32_t serial) const {
	const auto now = Compositor::time();

	return std::ranges::any_of(this->inputSerials, [&](const InputSerial& input) {
		return input.client == client && input.serial == serial
		    && now - input.time <= INPUT_SERIAL_LIFETIME;
	});
}

void Seat::pointerEnter(Surface* surface, QPointF position) {
	if (surface == this->mPointerFocus) return;
	if (this->mPointerFocus) this->pointerLeave(this->mPointerFocus);

	this->mPointerFocus = surface;
	QObject::connect(surface, &Surface::surfaceDestroyed, this, &Seat::onPointerFocusDestroyed);

	const auto serial = this->compositor->nextSerial();

	for (auto* resource: this->pointersFor(surface)) {
		this->pointer.send_enter(
		    resource->handle,
		    serial,
		    surface->resource()->handle,
		    wl_fixed_from_double(position.x()),
		    wl_fixed_from_double(position.y())
		);

		if (resource->version() >= 5) this->pointer.send_frame(resource->handle);
	}

	this->compositor->scheduleFlush();
}

void Seat::pointerLeave(Surface* surface) {
	if (!surface || surface != this->mPointerFocus) return;

	QObject::disconnect(surface, &Surface::surfaceDestroyed, this, &Seat::onPointerFocusDestroyed);
	this->mPointerFocus = nullptr;
	this->wheelRemainder = QPoint();

	const auto serial = this->compositor->nextSerial();

	for (auto* resource: this->pointersFor(surface)) {
		this->pointer.send_leave(resource->handle, serial, surface->resource()->handle);
		if (resource->version() >= 5) this->pointer.send_frame(resource->handle);
	}

	this->compositor->scheduleFlush();
}

void Seat::onPointerFocusDestroyed() {
	this->mPointerFocus = nullptr;
	this->wheelRemainder = QPoint();
}

void Seat::pointerMotion(Surface* surface, QPointF position) {
	if (!surface || surface != this->mPointerFocus) return;
	const auto time = Compositor::time();

	for (auto* resource: this->pointersFor(surface)) {
		this->pointer.send_motion(
		    resource->handle,
		    time,
		    wl_fixed_from_double(position.x()),
		    wl_fixed_from_double(position.y())
		);

		if (resource->version() >= 5) this->pointer.send_frame(resource->handle);
	}

	this->compositor->scheduleFlush();
}

void Seat::pointerButton(Surface* surface, Qt::MouseButton button, bool pressed) {
	if (!surface || surface != this->mPointerFocus) return;

	const auto code = buttonCode(button);
	if (code == 0) return;

	const auto serial = this->compositor->nextSerial();
	const auto time = Compositor::time();
	this->noteInput(surface, serial, pressed);

	for (auto* resource: this->pointersFor(surface)) {
		this->pointer.send_button(
		    resource->handle,
		    serial,
		    time,
		    code,
		    pressed ? Pointer::button_state_pressed : Pointer::button_state_released
		);

		if (resource->version() >= 5) this->pointer.send_frame(resource->handle);
	}

	this->compositor->scheduleFlush();
}

void Seat::pointerAxis(
    Surface* surface,
    QPoint angleDelta,
    QPoint pixelDelta,
    bool continuous,
    bool finished
) {
	if (!surface || surface != this->mPointerFocus) return;

	const auto time = Compositor::time();
	continuous = continuous || !pixelDelta.isNull() || (angleDelta.isNull() && finished);
	// Less than a pixel. Qt keeps it for the next one.
	if (continuous && pixelDelta.isNull() && !finished) return;

	// Wayland scrolls down and right on positive values, Qt's deltas are the other way around.
	const QPoint angle = -angleDelta;
	const QPoint pixels = -pixelDelta;

	QPoint steps;
	if (!continuous) {
		this->wheelRemainder += angle;
		steps = this->wheelRemainder / 120;
		this->wheelRemainder -= steps * 120;
	}

	for (auto* resource: this->pointersFor(surface)) {
		const auto version = resource->version();

		if (version >= 5) {
			this->pointer.send_axis_source(
			    resource->handle,
			    continuous ? Pointer::axis_source_finger : Pointer::axis_source_wheel
			);
		}

		for (const auto axis: {Pointer::axis_vertical_scroll, Pointer::axis_horizontal_scroll}) {
			const auto vertical = axis == Pointer::axis_vertical_scroll;

			if (continuous) {
				const auto value = vertical ? pixels.y() : pixels.x();

				if (value != 0) {
					this->pointer.send_axis(resource->handle, time, axis, wl_fixed_from_int(value));
				}

				if (finished && version >= 5) this->pointer.send_axis_stop(resource->handle, time, axis);
				continue;
			}

			const auto value = vertical ? angle.y() : angle.x();
			if (value == 0) continue;

			if (version >= 8) {
				this->pointer.send_axis_value120(resource->handle, axis, value);
			} else if (version >= 5) {
				const auto discrete = vertical ? steps.y() : steps.x();
				if (discrete != 0) this->pointer.send_axis_discrete(resource->handle, axis, discrete);
			}

			this->pointer.send_axis(
			    resource->handle,
			    time,
			    axis,
			    wl_fixed_from_double(value / 120.0 * WHEEL_NOTCH)
			);
		}

		if (version >= 5) this->pointer.send_frame(resource->handle);
	}

	this->compositor->scheduleFlush();
}

void Seat::keyboardEnter(Surface* surface) {
	if (surface == this->mKeyboardFocus) return;
	if (this->mKeyboardFocus) this->keyboardLeave(this->mKeyboardFocus);

	this->hostKeyboard->refresh();
	this->mKeyboardFocus = surface;
	this->pressedKeys.clear();
	QObject::connect(surface, &Surface::surfaceDestroyed, this, &Seat::onKeyboardFocusDestroyed);

	const auto serial = this->compositor->nextSerial();

	for (auto* resource: this->keyboardsFor(surface)) {
		this->keyboard.send_enter(resource->handle, serial, surface->resource()->handle, QByteArray());
	}

	this->sendModifiers(surface);

	this->compositor->scheduleFlush();
}

void Seat::keyboardLeave(Surface* surface) {
	if (!surface || surface != this->mKeyboardFocus) return;

	QObject::disconnect(surface, &Surface::surfaceDestroyed, this, &Seat::onKeyboardFocusDestroyed);

	// Keys still held are let go in the shell's own tracking, so a later focus starts clean.
	for (const auto key: this->pressedKeys) this->hostKeyboard->trackKey(key, false);
	this->pressedKeys.clear();
	this->mKeyboardFocus = nullptr;

	const auto serial = this->compositor->nextSerial();

	for (auto* resource: this->keyboardsFor(surface)) {
		this->keyboard.send_leave(resource->handle, serial, surface->resource()->handle);
	}

	this->compositor->scheduleFlush();
}

void Seat::onKeyboardFocusDestroyed() {
	for (const auto key: this->pressedKeys) this->hostKeyboard->trackKey(key, false);
	this->pressedKeys.clear();
	this->mKeyboardFocus = nullptr;
}

void Seat::keyboardKey(Surface* surface, uint32_t key, bool pressed, bool pastes) {
	if (!surface || surface != this->mKeyboardFocus) return;

	if (pressed) {
		if (this->pressedKeys.contains(key)) return;
		this->pressedKeys.append(key);
	} else if (!this->pressedKeys.removeOne(key)) {
		// The press went somewhere else; a release alone would confuse the worker.
		return;
	}

	// Before the key, which the worker answers by reading it.
	if (pressed && pastes && surface->session()) surface->session()->clipboard()->offerUserText();

	const auto serial = this->compositor->nextSerial();
	const auto time = Compositor::time();
	this->noteInput(surface, serial, pressed);

	for (auto* resource: this->keyboardsFor(surface)) {
		this->keyboard.send_key(
		    resource->handle,
		    serial,
		    time,
		    key,
		    pressed ? Keyboard::key_state_pressed : Keyboard::key_state_released
		);
	}

	this->hostKeyboard->trackKey(key, pressed);

	this->compositor->scheduleFlush();
}

void Seat::sendModifiers(Surface* surface) {
	const auto modifiers = this->hostKeyboard->modifiers();
	const auto serial = this->compositor->nextSerial();

	for (auto* resource: this->keyboardsFor(surface)) {
		this->keyboard.send_modifiers(
		    resource->handle,
		    serial,
		    modifiers.depressed,
		    modifiers.latched,
		    modifiers.locked,
		    modifiers.group
		);
	}

	this->compositor->scheduleFlush();
}

void Seat::onModifiersChanged() {
	if (this->mKeyboardFocus) this->sendModifiers(this->mKeyboardFocus);
}

void Seat::onKeymapChanged() {
	if (this->hostKeyboard->keymapFd() == -1) return;

	for (auto* resource: this->keyboard.resourceMap()) {
		this->keyboard.send_keymap(
		    resource->handle,
		    Keyboard::keymap_format_xkb_v1,
		    this->hostKeyboard->keymapFd(),
		    this->hostKeyboard->keymapSize()
		);
	}

	this->compositor->scheduleFlush();
}

// The worker repeats held keys itself.
void Seat::onRepeatInfoChanged() {
	for (auto* resource: this->keyboard.resourceMap()) {
		if (resource->version() < 4) continue;

		this->keyboard.send_repeat_info(
		    resource->handle,
		    this->hostKeyboard->repeatRate(),
		    this->hostKeyboard->repeatDelay()
		);
	}

	this->compositor->scheduleFlush();
}

} // namespace qs::sandbox
