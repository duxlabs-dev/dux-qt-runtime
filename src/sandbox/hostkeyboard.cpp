#include "hostkeyboard.hpp"
#include <cerrno>
#include <cstdint>
#include <cstdlib>
#include <cstring>

#include <fcntl.h>
#include <private/qwaylanddisplay_p.h>
#include <private/qwaylandinputdevice_p.h>
#include <private/qwaylandintegration_p.h>
#include <qbytearray.h>
#include <qguiapplication.h>
#include <qlogging.h>
#include <qloggingcategory.h>
#include <qobject.h>
#include <qtmetamacros.h>
#include <qtypes.h>
#include <sys/mman.h>
#include <unistd.h>
#include <wayland-client-protocol.h>
#include <xkbcommon/xkbcommon.h>

#include "../core/logcat.hpp"

namespace qs::sandbox {

namespace {
QS_LOGGING_CATEGORY(logKeyboard, "quickshell.sandbox.keyboard", QtWarningMsg);

constexpr uint32_t MAX_KEYMAP_SIZE = 4 * 1024 * 1024;

// A worker must not be able to write to a keymap other clients of the host compositor map,
// so it never gets the compositor's fd, only a sealed copy.
int sealedCopy(const QByteArray& data) {
	const auto fd = memfd_create("dux-qt-runtime-keymap", MFD_CLOEXEC | MFD_ALLOW_SEALING);
	if (fd == -1) return -1;

	auto remaining = data.size();
	const auto* cursor = data.constData();

	while (remaining > 0) {
		const auto count = write(fd, cursor, static_cast<size_t>(remaining));
		if (count == -1 && errno == EINTR) continue;

		if (count <= 0) {
			close(fd);
			return -1;
		}

		cursor += count; // NOLINT(cppcoreguidelines-pro-bounds-pointer-arithmetic)
		remaining -= count;
	}

#ifdef F_ADD_SEALS
	fcntl(fd, F_ADD_SEALS, F_SEAL_SHRINK | F_SEAL_GROW | F_SEAL_WRITE | F_SEAL_SEAL);
#endif

	return fd;
}
} // namespace

HostKeyboard::HostKeyboard(QObject* parent)
    : QObject(parent)
    , context(xkb_context_new(XKB_CONTEXT_NO_FLAGS)) {
	this->loadDefaultKeymap();
	this->refresh();
}

HostKeyboard::~HostKeyboard() {
	this->releaseKeyboard();
	if (this->state) xkb_state_unref(this->state);
	if (this->keymap) xkb_keymap_unref(this->keymap);
	if (this->context) xkb_context_unref(this->context);
	if (this->mKeymapFd != -1) close(this->mKeymapFd);
}

void HostKeyboard::loadDefaultKeymap() {
	if (!this->context) return;

	auto* keymap = xkb_keymap_new_from_names(this->context, nullptr, XKB_KEYMAP_COMPILE_NO_FLAGS);
	if (!keymap) {
		qCWarning(logKeyboard) << "Could not compile the default keymap.";
		return;
	}

	auto* text = xkb_keymap_get_as_string(keymap, XKB_KEYMAP_FORMAT_TEXT_V1);
	xkb_keymap_unref(keymap);
	if (!text) return;

	// The size sent with a keymap includes its terminator.
	this->setKeymap(QByteArray(text, static_cast<qsizetype>(strlen(text)) + 1));
	free(text); // NOLINT
}

bool HostKeyboard::setKeymap(const QByteArray& keymap) {
	if (!this->context || keymap.isEmpty()) return false;

	auto* parsed = xkb_keymap_new_from_buffer(
	    this->context,
	    keymap.constData(),
	    // NOLINTNEXTLINE(misc-include-cleaner)
	    strnlen(keymap.constData(), static_cast<size_t>(keymap.size())),
	    XKB_KEYMAP_FORMAT_TEXT_V1,
	    XKB_KEYMAP_COMPILE_NO_FLAGS
	);

	if (!parsed) return false;

	const auto fd = sealedCopy(keymap);
	if (fd == -1) {
		xkb_keymap_unref(parsed);
		return false;
	}

	if (this->state) xkb_state_unref(this->state);
	if (this->keymap) xkb_keymap_unref(this->keymap);
	if (this->mKeymapFd != -1) close(this->mKeymapFd);

	this->keymap = parsed;
	this->state = xkb_state_new(parsed);
	this->mKeymapFd = fd;
	this->mKeymapSize = static_cast<uint32_t>(keymap.size());
	if (!this->hostDriven) this->mModifiers = {};

	emit this->keymapChanged();
	return true;
}

void HostKeyboard::releaseKeyboard() {
	if (!this->keyboard) return;

	// NOLINTBEGIN(misc-include-cleaner)
	if (wl_keyboard_get_version(this->keyboard) >= WL_KEYBOARD_RELEASE_SINCE_VERSION) {
		wl_keyboard_release(this->keyboard);
	} else {
		wl_keyboard_destroy(this->keyboard);
	}
	// NOLINTEND(misc-include-cleaner)

	this->keyboard = nullptr;
}

uint32_t HostKeyboard::lastInputSerial() {
	if (QGuiApplication::platformName() != "wayland") return 0;
	auto* integration = QtWaylandClient::QWaylandIntegration::instance();
	return integration ? integration->display()->lastInputSerial() : 0;
}

void HostKeyboard::refresh() {
	if (QGuiApplication::platformName() != "wayland") return;

	auto* integration = QtWaylandClient::QWaylandIntegration::instance();
	auto* device = integration ? integration->display()->defaultInputDevice() : nullptr;
	auto* current = device ? device->keyboard() : nullptr;
	if (this->keyboard && current && current == this->seatKeyboard) return;

	// Nothing more comes through one the seat has lost, not even that a modifier was let go.
	if (this->keyboard) {
		this->releaseKeyboard();
		this->hostDriven = false;
		this->mModifiers = {};
		emit this->modifiersChanged();
	}

	if (!current) return;
	this->seatKeyboard = current;

	// NOLINTNEXTLINE(misc-include-cleaner)
	static const wl_keyboard_listener listener = {
	    .keymap = &HostKeyboard::onKeymap,
	    .enter = &HostKeyboard::onEnter,
	    .leave = &HostKeyboard::onLeave,
	    .key = &HostKeyboard::onKey,
	    .modifiers = &HostKeyboard::onModifiers,
	    .repeat_info = &HostKeyboard::onRepeatInfo,
	};

	this->keyboard = wl_seat_get_keyboard(device->wl_seat()); // NOLINT(misc-include-cleaner)
	if (!this->keyboard) return;
	wl_keyboard_add_listener(this->keyboard, &listener, this); // NOLINT(misc-include-cleaner)
}

void HostKeyboard::trackKey(uint32_t key, bool pressed) {
	if (this->hostDriven || !this->state) return;

	const auto changed =
	    xkb_state_update_key(this->state, key + 8, pressed ? XKB_KEY_DOWN : XKB_KEY_UP);
	if (changed == 0) return;

	this->mModifiers = {
	    .depressed = xkb_state_serialize_mods(this->state, XKB_STATE_MODS_DEPRESSED),
	    .latched = xkb_state_serialize_mods(this->state, XKB_STATE_MODS_LATCHED),
	    .locked = xkb_state_serialize_mods(this->state, XKB_STATE_MODS_LOCKED),
	    .group = xkb_state_serialize_layout(this->state, XKB_STATE_LAYOUT_EFFECTIVE),
	};

	emit this->modifiersChanged();
}

void HostKeyboard::onKeymap(
    void* data,
    wl_keyboard* /*keyboard*/,
    uint32_t format,
    int32_t fd,
    uint32_t size
) {
	auto* self = static_cast<HostKeyboard*>(data);

	// NOLINTNEXTLINE(misc-include-cleaner)
	if (format != WL_KEYBOARD_KEYMAP_FORMAT_XKB_V1 || size == 0 || size > MAX_KEYMAP_SIZE) {
		close(fd);
		return;
	}

	auto* mapped = mmap(nullptr, size, PROT_READ, MAP_PRIVATE, fd, 0);
	close(fd);
	if (mapped == MAP_FAILED) return;

	const auto keymap = QByteArray(static_cast<const char*>(mapped), size);
	munmap(mapped, size);

	self->hostDriven = true;
	if (!self->setKeymap(keymap)) qCWarning(logKeyboard) << "Could not use the host's keymap.";
}

void HostKeyboard::onEnter(
    void* /*data*/,
    wl_keyboard* /*keyboard*/,
    uint32_t /*serial*/,
    wl_surface* /*surface*/,
    wl_array* /*keys*/
) {}

void HostKeyboard::onLeave(
    void* /*data*/,
    wl_keyboard* /*keyboard*/,
    uint32_t /*serial*/,
    wl_surface* /*surface*/
) {}

void HostKeyboard::onKey(
    void* /*data*/,
    wl_keyboard* /*keyboard*/,
    uint32_t /*serial*/,
    uint32_t /*time*/,
    uint32_t /*key*/,
    uint32_t /*state*/
) {}

void HostKeyboard::onModifiers(
    void* data,
    wl_keyboard* /*keyboard*/,
    uint32_t /*serial*/,
    uint32_t depressed,
    uint32_t latched,
    uint32_t locked,
    uint32_t group
) {
	auto* self = static_cast<HostKeyboard*>(data);

	self->mModifiers = {
	    .depressed = depressed,
	    .latched = latched,
	    .locked = locked,
	    .group = group,
	};

	emit self->modifiersChanged();
}

void HostKeyboard::onRepeatInfo(
    void* data,
    wl_keyboard* /*keyboard*/,
    int32_t rate,
    int32_t delay
) {
	auto* self = static_cast<HostKeyboard*>(data);
	if (rate == self->mRepeatRate && delay == self->mRepeatDelay) return;
	self->mRepeatRate = rate;
	self->mRepeatDelay = delay;
	emit self->repeatInfoChanged();
}

} // namespace qs::sandbox
