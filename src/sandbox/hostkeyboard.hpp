#pragma once

#include <cstdint>

#include <qbytearray.h>
#include <qobject.h>
#include <qpointer.h>
#include <qtclasshelpermacros.h>
#include <qtmetamacros.h>

struct wl_keyboard;
struct wl_array; // NOLINT(readability-identifier-naming)
struct wl_surface;
struct xkb_context;
struct xkb_keymap;
struct xkb_state;

namespace qs::sandbox {

// The keymap and modifier state workers are given. On a wayland host both follow the real
// keyboard, through a second wl_keyboard on the shell's seat. Anywhere else the keymap is
// xkbcommon's default and modifiers are tracked from the keys forwarded.
class HostKeyboard: public QObject {
	Q_OBJECT;

public:
	struct Modifiers {
		uint32_t depressed = 0;
		uint32_t latched = 0;
		uint32_t locked = 0;
		uint32_t group = 0;
	};

	explicit HostKeyboard(QObject* parent);
	~HostKeyboard() override;
	Q_DISABLE_COPY_MOVE(HostKeyboard);

	// A sealed copy, safe to hand to a worker. -1 if no keymap could be made.
	[[nodiscard]] int keymapFd() const { return this->mKeymapFd; }
	[[nodiscard]] uint32_t keymapSize() const { return this->mKeymapSize; }
	[[nodiscard]] Modifiers modifiers() const { return this->mModifiers; }
	[[nodiscard]] int repeatRate() const { return this->mRepeatRate; }
	[[nodiscard]] int repeatDelay() const { return this->mRepeatDelay; }

	// Follows the host's keyboard if it has appeared, gone or been replaced since.
	void refresh();
	// Of the last press or release the shell was given, 0 where it has no such number.
	[[nodiscard]] static uint32_t lastInputSerial();
	void trackKey(uint32_t key, bool pressed);

signals:
	void keymapChanged();
	void modifiersChanged();
	void repeatInfoChanged();

private:
	void releaseKeyboard();
	bool setKeymap(const QByteArray& keymap);
	void loadDefaultKeymap();

	static void
	onKeymap(void* data, wl_keyboard* keyboard, uint32_t format, int32_t fd, uint32_t size);
	static void
	onEnter(void* data, wl_keyboard* keyboard, uint32_t serial, wl_surface* surface, wl_array* keys);
	static void onLeave(void* data, wl_keyboard* keyboard, uint32_t serial, wl_surface* surface);
	static void onKey(
	    void* data,
	    wl_keyboard* keyboard,
	    uint32_t serial,
	    uint32_t time,
	    uint32_t key,
	    uint32_t state
	);
	static void onModifiers(
	    void* data,
	    wl_keyboard* keyboard,
	    uint32_t serial,
	    uint32_t depressed,
	    uint32_t latched,
	    uint32_t locked,
	    uint32_t group
	);
	static void onRepeatInfo(void* data, wl_keyboard* keyboard, int32_t rate, int32_t delay);

	wl_keyboard* keyboard = nullptr;
	// Qt's own object for the seat's keyboard, which goes and comes back with it.
	QPointer<QObject> seatKeyboard;
	// Modifiers come from the host's keyboard instead of the forwarded keys.
	bool hostDriven = false;
	xkb_context* context = nullptr;
	xkb_keymap* keymap = nullptr;
	xkb_state* state = nullptr;
	int mKeymapFd = -1;
	uint32_t mKeymapSize = 0;
	Modifiers mModifiers;
	int mRepeatRate = 25;
	int mRepeatDelay = 400;
};

} // namespace qs::sandbox
