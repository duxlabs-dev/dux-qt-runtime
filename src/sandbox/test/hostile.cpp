#include "hostile.hpp"
#include <algorithm>
#include <array>
#include <atomic>
#include <cerrno>
#include <chrono>
#include <cmath>
#include <cstdint>
#include <cstring>
#include <functional>
#include <string>
#include <thread>

#include <fcntl.h>
#include <qclipboard.h>
#include <qelapsedtimer.h>
#include <qguiapplication.h>
#include <qimage.h>
#include <qlist.h>
#include <qlogging.h>
#include <qmargins.h>
#include <qnamespace.h>
#include <qpoint.h>
#include <qpointer.h>
#include <qqmlengine.h>
#include <qrect.h>
#include <qscopeguard.h>
#include <qscreen.h>
#include <qsize.h>
#include <qstring.h>
#include <qtenvironmentvariables.h>
#include <qtestcase.h>
#include <qtestdata.h>
#include <qtestsupport_core.h>
#include <qtypes.h>
#include <sys/mman.h>
#include <sys/poll.h>
#include <sys/resource.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <unistd.h>
#include <wayland-client-core.h>
#include <wayland-client-protocol.h>
#include <wayland-util.h>
#include <wayland-wlr-layer-shell-unstable-v1-client-protocol.h>
#include <wayland-xdg-shell-client-protocol.h>

#include "../compositor.hpp"
#include "../layershell.hpp"
#include "../seat.hpp"
#include "../surface.hpp"
#include "../surfaceitem.hpp"
#include "../surfaceviewer.hpp"
#include "../xdgshell.hpp"
#include "support.hpp"

using namespace qs::sandbox;

namespace {

struct Client {
	wl_display* display = nullptr;
	wl_compositor* compositor = nullptr;
	wl_shm* shm = nullptr;
	xdg_wm_base* wmBase = nullptr;
	wl_seat* seat = nullptr;
	wl_data_device_manager* dataDevices = nullptr;
	zwlr_layer_shell_v1* layerShell = nullptr;
	QList<wl_output*> outputs;
	QString lastOutputName;
	uint32_t configureSerial = 0;

	[[nodiscard]] bool roundtrip() const { return wl_display_roundtrip(this->display) != -1; }

	// Hands its memory to keepFd if there is one.
	[[nodiscard]] wl_buffer* createBuffer(
	    int width,
	    int height,
	    uint32_t format = WL_SHM_FORMAT_ARGB8888,
	    int* keepFd = nullptr
	) const {
		const auto stride = width * 4;
		const auto size = static_cast<off_t>(stride) * height;
		const auto fd = memfd_create("hostile", MFD_CLOEXEC);
		if (ftruncate(fd, size) != 0) qFatal("ftruncate failed");

		auto* pool = wl_shm_create_pool(this->shm, fd, static_cast<int32_t>(size));
		auto* buffer = wl_shm_pool_create_buffer(pool, 0, width, height, stride, format);
		wl_shm_pool_destroy(pool);
		if (keepFd) *keepFd = fd;
		else close(fd);
		return buffer;
	}

	struct Window {
		wl_surface* surface = nullptr;
		xdg_surface* xdgSurface = nullptr;
		xdg_toplevel* toplevel = nullptr;
	};

	// A toplevel that has acknowledged its first configure.
	[[nodiscard]] Window createWindow(const char* title) {
		static const xdg_surface_listener listener = {
		    .configure = [](void* data, xdg_surface* /*surface*/, uint32_t serial) {
			    static_cast<Client*>(data)->configureSerial = serial;
		    },
		};

		Window window;
		window.surface = wl_compositor_create_surface(this->compositor);
		window.xdgSurface = xdg_wm_base_get_xdg_surface(this->wmBase, window.surface);
		xdg_surface_add_listener(window.xdgSurface, &listener, this);
		window.toplevel = xdg_surface_get_toplevel(window.xdgSurface);
		xdg_toplevel_set_title(window.toplevel, title);
		wl_surface_commit(window.surface);
		(void) this->roundtrip();
		xdg_surface_ack_configure(window.xdgSurface, this->configureSerial);
		return window;
	}

	void draw(const Window& window, int width, int height) const {
		wl_surface_attach(window.surface, this->createBuffer(width, height), 0, 0);
		wl_surface_commit(window.surface);
	}
};

void onGlobal(
    void* data,
    wl_registry* registry,
    uint32_t name,
    const char* interface,
    uint32_t /*version*/
) {
	auto* client = static_cast<Client*>(data);

	if (strcmp(interface, "wl_compositor") == 0) {
		client->compositor =
		    static_cast<wl_compositor*>(wl_registry_bind(registry, name, &wl_compositor_interface, 4));
	} else if (strcmp(interface, "wl_shm") == 0) {
		client->shm = static_cast<wl_shm*>(wl_registry_bind(registry, name, &wl_shm_interface, 1));
	} else if (strcmp(interface, "xdg_wm_base") == 0) {
		client->wmBase =
		    static_cast<xdg_wm_base*>(wl_registry_bind(registry, name, &xdg_wm_base_interface, 1));
	} else if (strcmp(interface, "wl_seat") == 0) {
		client->seat = static_cast<wl_seat*>(wl_registry_bind(registry, name, &wl_seat_interface, 5));
	} else if (strcmp(interface, "wl_data_device_manager") == 0) {
		client->dataDevices = static_cast<wl_data_device_manager*>(
		    wl_registry_bind(registry, name, &wl_data_device_manager_interface, 3)
		);
	} else if (strcmp(interface, "zwlr_layer_shell_v1") == 0) {
		client->layerShell = static_cast<zwlr_layer_shell_v1*>(
		    wl_registry_bind(registry, name, &zwlr_layer_shell_v1_interface, 4)
		);
	} else if (strcmp(interface, "wl_output") == 0) {
		static const wl_output_listener listener = {
		    .geometry = [](void*,
		                   wl_output*,
		                   int32_t,
		                   int32_t,
		                   int32_t,
		                   int32_t,
		                   int32_t,
		                   const char*,
		                   const char*,
		                   int32_t) {},
		    .mode = [](void*, wl_output*, uint32_t, int32_t, int32_t, int32_t) {},
		    .done = [](void*, wl_output*) {},
		    .scale = [](void*, wl_output*, int32_t) {},
		    .name =
		        [](void* data, wl_output* /*output*/, const char* name) {
			        static_cast<Client*>(data)->lastOutputName = QString::fromUtf8(name);
		        },
		    .description = [](void*, wl_output*, const char*) {},
		};

		auto* output =
		    static_cast<wl_output*>(wl_registry_bind(registry, name, &wl_output_interface, 4));
		wl_output_add_listener(output, &listener, client);
		client->outputs.append(output);
	}
}

struct Run {
	// What the client's code returned.
	bool result = false;
	// If the server ended the connection, and the protocol error it gave.
	bool kicked = false;
	int error = -1;
};

using ClientBody = std::function<bool(Client&)>;
using SessionStep = std::function<void(ClientSession*)>;

// Runs the client on its own thread while this one serves it. `during` is polled until the
// client is done, `after` runs then, with the client still connected.
Run run(
    const ClientBody& body,
    const SessionStep& after = {},
    const SessionStep& during = {},
    const SessionStep& setup = {}
) {
	std::array<int, 2> fds {};

	if (socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0, fds.data()) != 0) {
		qFatal("socketpair failed");
	}

	Run run;
	auto* session = ClientSession::create(fds.at(0), qApp);
	if (setup) setup(session);

	std::atomic<bool> done = false;

	auto thread = std::thread([&] {
		Client client;
		client.display = wl_display_connect_to_fd(fds.at(1));

		static const wl_registry_listener listener = {
		    .global = &onGlobal,
		    .global_remove = [](void* /*data*/, wl_registry* /*registry*/, uint32_t /*name*/) {},
		};

		auto* registry = wl_display_get_registry(client.display);
		wl_registry_add_listener(registry, &listener, &client);
		wl_display_roundtrip(client.display);
		// Again, for what the globals send once bound.
		wl_display_roundtrip(client.display);

		run.result = body(client);
		wl_display_flush(client.display);

		if (wl_display_get_error(client.display) == EPROTO) {
			run.error = static_cast<int>(wl_display_get_protocol_error(client.display, nullptr, nullptr));
		}

		done = true;

		while (wl_display_dispatch(client.display) != -1) {}
		wl_display_disconnect(client.display);
	});

	const auto finished = QTest::qWaitFor(
	    [&] {
		    if (during && session->client()) during(session);
		    return done.load();
	    },
	    20000
	);

	if (!finished) qFatal("client did not finish");
	if (after) after(session);

	run.kicked = session->client() == nullptr;
	delete session;
	Compositor::instance()->scheduleFlush();
	QTest::qWait(0);
	thread.join();
	return run;
}

} // namespace

void TestHostileClient::wellBehaved() {
	QImage image;

	const auto result = run(
	    [](Client& client) {
		    const auto window = client.createWindow("fine");
		    // Fresh memory, so the byte that alpha would be in is zero.
		    auto* buffer = client.createBuffer(64, 32, WL_SHM_FORMAT_XRGB8888);
		    wl_surface_attach(window.surface, buffer, 0, 0);
		    wl_surface_damage_buffer(window.surface, 0, 0, 64, 32);
		    wl_surface_commit(window.surface);
		    return client.roundtrip();
	    },
	    [&](ClientSession* session) {
		    QCOMPARE(session->toplevels().size(), 1);
		    auto* toplevel = session->toplevels().first();
		    QCOMPARE(toplevel->title(), "fine");
		    QVERIFY(toplevel->isMapped());
		    image = toplevel->surface()->image();
	    }
	);

	QVERIFY(result.result);
	QVERIFY(!result.kicked);
	QCOMPARE(image.size(), QSize(64, 32));
	// The bytes, as QImage calls these pixels opaque either way. A texture does not.
	const auto* bytes = image.constBits();
	QCOMPARE(bytes[3], static_cast<uchar>(0xff));                       // NOLINT
	QCOMPARE(bytes[image.sizeInBytes() - 1], static_cast<uchar>(0xff)); // NOLINT
	QCOMPARE(bytes[0], static_cast<uchar>(0));                          // NOLINT
}

// An item that goes from one window to another tells them apart by these.
void TestHostileClient::contentSerials() {
	const auto result = run(
	    [](Client& client) {
		    client.draw(client.createWindow("one"), 16, 16);
		    client.draw(client.createWindow("two"), 16, 16);
		    return client.roundtrip();
	    },
	    [](ClientSession* session) {
		    const auto* one = session->toplevelNamed("one")->surface();
		    const auto* two = session->toplevelNamed("two")->surface();
		    QVERIFY(one->hasContent() && two->hasContent());
		    QVERIFY(one->serial() != two->serial());
	    }
	);

	QVERIFY(result.result);
}

// A client may acknowledge an older configure while a newer one is on its way.
void TestHostileClient::ackOfEarlierConfigure() {
	std::atomic<bool> reconfigured = false;
	uint32_t firstSerial = 0;

	const auto result = run(
	    [&](Client& client) {
		    static const xdg_surface_listener listener = {
		        .configure = [](void* data, xdg_surface* /*surface*/, uint32_t serial) {
			        auto* first = static_cast<uint32_t*>(data);
			        if (*first == 0) *first = serial;
		        },
		    };

		    auto* surface = wl_compositor_create_surface(client.compositor);
		    auto* xdgSurface = xdg_wm_base_get_xdg_surface(client.wmBase, surface);
		    xdg_surface_add_listener(xdgSurface, &listener, &firstSerial);
		    xdg_surface_get_toplevel(xdgSurface);
		    wl_surface_commit(surface);
		    if (!client.roundtrip()) return false;

		    while (!reconfigured) std::this_thread::sleep_for(std::chrono::milliseconds(1));
		    if (!client.roundtrip()) return false;

		    xdg_surface_ack_configure(xdgSurface, firstSerial);
		    wl_surface_attach(surface, client.createBuffer(16, 16), 0, 0);
		    wl_surface_commit(surface);
		    return client.roundtrip();
	    },
	    {},
	    [&](ClientSession* session) {
		    if (reconfigured || session->toplevels().isEmpty()) return;
		    session->toplevels().first()->setActivated(true);
		    reconfigured = true;
	    }
	);

	QVERIFY(result.result);
	QVERIFY(!result.kicked);
}

// Reading a mapping past the end of its file would raise SIGBUS in the shell.
void TestHostileClient::truncatedPool() {
	const auto result = run([](Client& client) {
		const auto window = client.createWindow("truncated");
		auto fd = -1;
		auto* buffer = client.createBuffer(256, 256, WL_SHM_FORMAT_ARGB8888, &fd);
		if (!client.roundtrip() || ftruncate(fd, 0) != 0) return false;
		close(fd);
		wl_surface_attach(window.surface, buffer, 0, 0);
		wl_surface_commit(window.surface);
		return !client.roundtrip();
	});

	QVERIFY(result.result);
	QVERIFY(result.kicked);
}

// Memory the client never wrote to stays unallocated, whatever the shell does with it.
void TestHostileClient::sparsePool() {
	struct stat info = {};

	const auto result = run([&](Client& client) {
		const auto window = client.createWindow("sparse");
		auto fd = -1;
		auto* buffer = client.createBuffer(1024, 1024, WL_SHM_FORMAT_ARGB8888, &fd);
		wl_surface_attach(window.surface, buffer, 0, 0);
		wl_surface_commit(window.surface);
		const auto shown = client.roundtrip() && fstat(fd, &info) == 0;
		close(fd);
		return shown;
	});

	QVERIFY(result.result);
	QVERIFY(!result.kicked);
	QCOMPARE(info.st_size, 1024 * 1024 * 4);
	QCOMPARE(info.st_blocks, 0);
}

void TestHostileClient::limits_data() {
	QTest::addColumn<QString>("reason");
	QTest::addColumn<ClientBody>("body");

	const auto row = [](const char* name, const char* reason, const ClientBody& body) {
		QTest::newRow(name) << QString(reason) << body;
	};

	row("buffer size", "buffer size out of range", [](Client& client) {
		client.draw(client.createWindow("huge"), limits::MAX_BUFFER_AXIS + 1, 4);
		return client.roundtrip();
	});

	row("memory", "surface contents over the memory limit", [](Client& client) {
		constexpr qint64 side = 4096;
		constexpr auto fitting = limits::MAX_SESSION_BYTES / (side * side * 4);
		for (auto i = 0; i <= fitting; i++) {
			client.draw(client.createWindow("large"), static_cast<int>(side), static_cast<int>(side));
			if (!client.roundtrip()) return false;
			// Slow enough that the copying is not what ends this.
			std::this_thread::sleep_for(std::chrono::milliseconds(400));
		}

		return true;
	});

	row("surfaces", "too many surfaces", [](Client& client) {
		for (auto i = 0; i <= limits::MAX_SURFACES; i++)
			wl_compositor_create_surface(client.compositor);
		return client.roundtrip();
	});

	// Pointers have no limit of their own.
	row("objects", "too many protocol objects", [](Client& client) {
		for (auto i = 0; i < limits::MAX_RESOURCES * 2; i++) wl_seat_get_pointer(client.seat);
		return client.roundtrip();
	});

	row("frame callbacks", "too many frame callbacks", [](Client& client) {
		auto* surface = wl_compositor_create_surface(client.compositor);
		for (auto i = 0; i <= limits::MAX_FRAME_CALLBACKS; i++) wl_surface_frame(surface);
		return client.roundtrip();
	});

	// Each of these is gone at once, but libwayland keeps a place for each number.
	row("numbers", "too many protocol objects", [](Client& client) {
		// After the numbers that are free again come new ones, and one after another.
		uint32_t last = 0;
		for (auto i = 0; i < 100; i++) {
			// NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
			auto* callback = reinterpret_cast<wl_proxy*>(wl_display_sync(client.display));
			last = std::max(last, wl_proxy_get_id(callback));
		}
		wl_display_flush(client.display);
		const auto fd = wl_display_get_fd(client.display);

		std::array<char, 4096> answers {};

		for (uint32_t i = 1; i < 40000; i++) {
			while (recv(fd, answers.data(), answers.size(), MSG_DONTWAIT) > 0) {}
			// wl_display.sync, on the object with the number 1.
			const std::array<uint32_t, 3> request = {1, 12U << 16U, last + i};
			if (send(fd, request.data(), sizeof(request), MSG_NOSIGNAL) != sizeof(request)) return false;
		}

		return true;
	});

	row("region", "region too complex", [](Client& client) {
		auto* region = wl_compositor_create_region(client.compositor);
		// Diagonal, so that no two merge.
		for (auto i = 0; i < limits::MAX_REGION_RECTS * 2; i++)
			wl_region_add(region, i * 2, i * 2, 1, 1);
		return client.roundtrip();
	});

	row("commits", "committing faster than frames can be shown", [](Client& client) {
		auto* surface = wl_compositor_create_surface(client.compositor);

		for (auto i = 0; i < limits::MAX_COMMITS_PER_SECOND * 3; i++) {
			wl_surface_commit(surface);
			// Keeps within the server's read buffer.
			if (i % 100 == 99 && !client.roundtrip()) return false;
		}

		return client.roundtrip();
	});

	// Each of these has the shell copy 16 MiB, for a window that no one looks at.
	row("copies", "committing faster than frames can be shown", [](Client& client) {
		const auto window = client.createWindow("busy");
		auto* buffer = client.createBuffer(2048, 2048);

		for (auto i = 0; i < 60; i++) {
			wl_surface_attach(window.surface, buffer, 0, 0);
			wl_surface_damage_buffer(window.surface, 0, 0, 2048, 2048);
			wl_surface_commit(window.surface);
			if (!client.roundtrip()) return false;
		}

		return true;
	});

	row("copiesOfNewSurfaces", "committing faster than frames can be shown", [](Client& client) {
		auto* buffer = client.createBuffer(2048, 2048);

		for (auto i = 0; i < 60; i++) {
			auto* surface = wl_compositor_create_surface(client.compositor);
			wl_surface_attach(surface, buffer, 0, 0);
			wl_surface_damage_buffer(surface, 0, 0, 2048, 2048);
			wl_surface_commit(surface);
			wl_surface_destroy(surface);
			if (!client.roundtrip()) return false;
		}

		return true;
	});

	// Few bytes, but the shell reads each row on its own.
	row("rows", "committing faster than frames can be shown", [](Client& client) {
		const auto window = client.createWindow("tall");
		const auto fd = memfd_create("hostile", MFD_CLOEXEC);
		if (ftruncate(fd, 64L * 8192) != 0) qFatal("ftruncate failed");
		auto* pool = wl_shm_create_pool(client.shm, fd, 64 * 8192);
		close(fd);
		auto* buffer = wl_shm_pool_create_buffer(pool, 0, 1, 8192, 64, WL_SHM_FORMAT_ARGB8888);

		for (auto i = 0; i < 100; i++) {
			wl_surface_attach(window.surface, buffer, 0, 0);
			wl_surface_damage_buffer(window.surface, 0, 0, 1, 8192);
			wl_surface_commit(window.surface);
			if (!client.roundtrip()) return false;
		}

		return true;
	});

	// The shell keeps a file open for each.
	row("pools", "too many buffers", [](Client& client) {
		for (auto i = 0; i <= limits::MAX_BUFFER_FDS; i++) {
			(void) client.createBuffer(8, 8);
			if (i % 20 == 19 && !client.roundtrip()) return false;
		}

		return client.roundtrip();
	});

	// The shell opens a window for each, so they count as more than one commit.
	row("popups", "committing faster than frames can be shown", [](Client& client) {
		const auto window = client.createWindow("owner");
		auto* positioner = xdg_wm_base_create_positioner(client.wmBase);
		xdg_positioner_set_size(positioner, 60, 40);
		xdg_positioner_set_anchor_rect(positioner, 10, 20, 30, 10);

		// One at a time, so that MAX_POPUPS is not what ends this.
		for (auto i = 0; i < limits::MAX_COMMITS_PER_SECOND; i++) {
			auto* surface = wl_compositor_create_surface(client.compositor);
			auto* xdgSurface = xdg_wm_base_get_xdg_surface(client.wmBase, surface);
			auto* popup = xdg_surface_get_popup(xdgSurface, window.xdgSurface, positioner);
			xdg_popup_destroy(popup);
			xdg_surface_destroy(xdgSurface);
			wl_surface_destroy(surface);
			if (i % 10 == 9 && !client.roundtrip()) return false;
		}

		return client.roundtrip();
	});

	// The shell can have to open a window's popups again when its name changes.
	row("names", "committing faster than frames can be shown", [](Client& client) {
		const auto window = client.createWindow("owner");
		auto* positioner = xdg_wm_base_create_positioner(client.wmBase);
		xdg_positioner_set_size(positioner, 60, 40);
		xdg_positioner_set_anchor_rect(positioner, 10, 20, 30, 10);
		auto* surface = wl_compositor_create_surface(client.compositor);
		auto* xdgSurface = xdg_wm_base_get_xdg_surface(client.wmBase, surface);
		xdg_surface_get_popup(xdgSurface, window.xdgSurface, positioner);

		for (auto i = 0; i < 100; i++) {
			xdg_toplevel_set_title(window.toplevel, i % 2 == 0 ? "other" : "owner");
			if (!client.roundtrip()) return false;
		}

		return true;
	});
}

void TestHostileClient::limits() {
	QFETCH(const QString, reason);
	QFETCH(const ClientBody, body);

	QTest::ignoreMessage(QtWarningMsg, qPrintable("Disconnecting sandboxed client: " + reason));

	const auto result = run(body);
	QVERIFY(!result.result);
	QVERIFY(result.kicked);
}

// What a large screen or several lively windows need.
void TestHostileClient::withinLimits_data() {
	QTest::addColumn<ClientBody>("body");
	const auto row = [](const char* name, const ClientBody& body) { QTest::newRow(name) << body; };

	row("large screens", [](Client& client) {
		for (const auto* title: {"one", "two"}) {
			client.draw(client.createWindow(title), 7680, 4320);
			if (!client.roundtrip()) return false;
		}

		return true;
	});

	row("busy windows", [](Client& client) {
		QList<Client::Window> windows;

		for (auto i = 0; i < 5; i++) {
			windows.append(client.createWindow("busy"));
			client.draw(windows.last(), 8, 8);
		}

		// All in one second, which is what they are counted for.
		if (!client.roundtrip()) return false;
		const auto second = Compositor::time() / 1000;
		while (Compositor::time() / 1000 == second) {
			std::this_thread::sleep_for(std::chrono::milliseconds(1));
		}

		for (auto i = 0; i < 280; i++) {
			for (const auto& window: windows) wl_surface_commit(window.surface);
			if (i % 20 == 19 && !client.roundtrip()) return false;
		}

		return true;
	});

	const auto closesWindows = [](Client& client, int times, qsizetype left) {
		QList<Client::Window> windows;
		const auto second = Compositor::time() / 1000;
		while (Compositor::time() / 1000 == second) {
			std::this_thread::sleep_for(std::chrono::milliseconds(1));
		}

		for (auto i = 0; i < 8; i++) {
			windows.append(client.createWindow("busy"));
			client.draw(windows.last(), 8, 8);
		}

		const auto draw = [&](int times) {
			for (auto i = 0; i < times; i++) {
				for (const auto& window: windows) wl_surface_commit(window.surface);
			}

			return client.roundtrip();
		};

		if (!draw(times)) return false;

		while (windows.size() > left) {
			const auto window = windows.takeLast();
			xdg_toplevel_destroy(window.toplevel);
			xdg_surface_destroy(window.xdgSurface);
			wl_surface_destroy(window.surface);
		}

		return draw(50);
	};

	row("some windows closed", [=](Client& client) { return closesWindows(client, 220, 5); });
	row("most windows closed", [=](Client& client) { return closesWindows(client, 120, 3); });

	row("round mask", [](Client& client) {
		constexpr auto radius = 540;
		auto* region = wl_compositor_create_region(client.compositor);

		for (auto y = -radius; y < radius; y++) {
			const auto half = static_cast<int>(std::sqrt((radius * radius) - (y * y)));
			wl_region_add(region, radius - half, y + radius, half * 2, 1);
			if (y % 100 == 0 && !client.roundtrip()) return false;
		}

		return client.roundtrip();
	});

	// Nobody sees these, so nobody answers.
	row("unseen frames", [](Client& client) {
		const auto window = client.createWindow("unseen");
		client.draw(window, 8, 8);

		for (auto i = 0; i < limits::MAX_FRAME_CALLBACKS * 2; i++) {
			wl_surface_frame(window.surface);
			wl_surface_commit(window.surface);
		}

		return client.roundtrip();
	});
}

void TestHostileClient::withinLimits() {
	QFETCH(const ClientBody, body);
	const auto result = run(body);
	QVERIFY(result.result);
	QVERIFY(!result.kicked);
}

// A window that several items show is drawn for the best of those that can be seen.
void TestHostileClient::viewers() {
	const auto result = run(
	    [](Client& client) {
		    const auto window = client.createWindow("shared");
		    auto* region = wl_compositor_create_region(client.compositor);
		    wl_region_add(region, 0, 0, 100, 40);
		    wl_surface_set_input_region(window.surface, region);
		    client.draw(window, 120, 80);
		    return client.roundtrip();
	    },
	    [](ClientSession* session) {
		    auto* surface = session->toplevels().first()->surface();
		    SurfaceViewer sharp = {.showing = true, .scale = 2};
		    SurfaceViewer plain = {.showing = true, .scale = 1.25};
		    surface->addViewer(&sharp);
		    surface->addViewer(&plain);
		    surface->viewersChanged();
		    QCOMPARE(surface->preferredScale(), 2.0);
		    sharp.showing = false;
		    surface->viewersChanged();
		    QCOMPARE(surface->preferredScale(), 1.25);
		    plain.showing = false;
		    surface->viewersChanged();
		    QCOMPARE(surface->preferredScale(), 2.0);
		    surface->removeViewer(&sharp);
		    QCOMPARE(surface->preferredScale(), 1.25);
		    surface->removeViewer(&plain);

		    auto item = SandboxSurface();
		    item.setSize(QSizeF(200, 200));
		    QVERIFY(!item.contains(QPointF(5, 5)));
		    item.setName("shared");
		    item.setSession(session);
		    QVERIFY(item.contains(QPointF(99.9, 39.9)));
		    QVERIFY(!item.contains(QPointF(100, 12)) && !item.contains(QPointF(12, 40)));

		    // What hears of the size can take the window away.
		    item.setSession(nullptr);
		    QObject::connect(&item, &SandboxSurface::surfaceSizeChanged, &item, [&item] {
			    item.setName("other");
		    });
		    item.setSession(session);
		    QVERIFY(!item.isMapped());
		    QCOMPARE(item.surfaceSize(), QSize(0, 0));
	    }
	);

	QVERIFY(result.result);
	QVERIFY(!result.kicked);
}

// The window is on a screen before the client knows of that.
void TestHostileClient::lateOutput() {
	std::atomic<int> entered = 0; // NOLINT(misc-const-correctness)

	const auto result = run([&](Client& client) {
		static const wl_surface_listener listener = [] {
			wl_surface_listener listener {};
			listener.enter = [](void* data, wl_surface*, wl_output*) {
				(*static_cast<std::atomic<int>*>(data))++;
			};
			listener.leave = [](void*, wl_surface*, wl_output*) {};
			return listener;
		}();

		const auto window = client.createWindow("owner");
		wl_surface_add_listener(window.surface, &listener, &entered);
		client.draw(window, 8, 8);
		if (!client.roundtrip() || entered != 1) return false;

		static const wl_registry_listener again = {
		    .global = &onGlobal,
		    .global_remove = [](void*, wl_registry*, uint32_t) {},
		};

		wl_registry_add_listener(wl_display_get_registry(client.display), &again, &client);
		return client.roundtrip() && client.roundtrip() && entered == 2;
	});

	QVERIFY(result.result);
	QVERIFY(!result.kicked);
}

// Slow enough, a finger moves less than a pixel. Qt says so with an angle alone.
void TestHostileClient::fingerScroll() {
	// NOLINTNEXTLINE(misc-const-correctness)
	struct Axis {
		std::atomic<int> sources = 0;
		std::atomic<int> moved = 0;
		std::atomic<uint32_t> source = 99;
	} axis;

	std::atomic<bool> mapped = false; // NOLINT(misc-const-correctness)
	auto scrolled = false;

	const auto result = run(
	    [&](Client& client) {
		    static const auto listener = [] {
			    wl_pointer_listener listener {};
			    listener.enter = [](void*, wl_pointer*, uint32_t, wl_surface*, wl_fixed_t, wl_fixed_t) {};
			    listener.frame = [](void*, wl_pointer*) {};
			    listener.axis = [](void* data, wl_pointer*, uint32_t, uint32_t, wl_fixed_t value) {
				    static_cast<Axis*>(data)->moved += wl_fixed_to_int(value);
			    };
			    listener.axis_source = [](void* data, wl_pointer*, uint32_t source) {
				    static_cast<Axis*>(data)->sources++;
				    static_cast<Axis*>(data)->source = source;
			    };
			    listener.axis_discrete = [](void*, wl_pointer*, uint32_t, int32_t) {};
			    return listener;
		    }();

		    wl_pointer_add_listener(wl_seat_get_pointer(client.seat), &listener, &axis);
		    client.draw(client.createWindow("owner"), 120, 80);
		    if (!client.roundtrip()) return false;
		    mapped = true;

		    while (axis.moved == 0) {
			    if (wl_display_dispatch(client.display) == -1) return false;
		    }

		    return axis.sources == 1 && axis.source == WL_POINTER_AXIS_SOURCE_FINGER && axis.moved == 1;
	    },
	    {},
	    [&](ClientSession* session) {
		    if (!mapped || scrolled) return;
		    scrolled = true;
		    auto* seat = Compositor::instance()->seat();
		    auto* surface = session->toplevels().first()->surface();
		    seat->pointerEnter(surface, QPointF(1, 1));
		    seat->pointerAxis(surface, QPoint(0, -4), QPoint(), true, false);
		    seat->pointerAxis(surface, QPoint(0, -4), QPoint(0, -1), true, false);
	    }
	);

	QVERIFY(result.result);
}

// What each worker may have does not count on the others having theirs.
void TestHostileClient::sharedFiles() {
	struct rlimit before = {};
	QCOMPARE(getrlimit(RLIMIT_NOFILE, &before), 0);
	const auto restore = qScopeGuard([&] { setrlimit(RLIMIT_NOFILE, &before); });
	auto few = before;
	few.rlim_cur = 200;
	QCOMPARE(setrlimit(RLIMIT_NOFILE, &few), 0);

	QTest::ignoreMessage(
	    QtWarningMsg,
	    "Disconnecting sandboxed client: too many buffers for the files the shell has left"
	);

	const auto greedy = run([](Client& client) {
		for (auto i = 0; i != limits::MAX_BUFFER_FDS; i++) {
			(void) client.createBuffer(8, 8);
			if (!client.roundtrip()) return false;
		}

		return true;
	});

	QVERIFY(greedy.kicked);

	const auto modest = run([](Client& client) {
		client.draw(client.createWindow("fine"), 8, 8);
		return client.roundtrip();
	});

	QVERIFY(modest.result && !modest.kicked);
}

void TestHostileClient::destroyOutOfOrder() {
	const auto result = run([](Client& client) {
		// The surface before its role objects.
		const auto first = client.createWindow("first");
		wl_surface_destroy(first.surface);
		xdg_toplevel_set_title(first.toplevel, "after");
		xdg_surface_set_window_geometry(first.xdgSurface, 0, 0, 1, 1);
		xdg_toplevel_destroy(first.toplevel);
		xdg_surface_destroy(first.xdgSurface);
		if (!client.roundtrip()) return false;

		// A buffer while it is pending.
		const auto second = client.createWindow("second");
		auto* buffer = client.createBuffer(8, 8);
		wl_surface_attach(second.surface, buffer, 0, 0);
		wl_buffer_destroy(buffer);
		wl_surface_commit(second.surface);
		wl_surface_frame(second.surface);
		wl_surface_destroy(second.surface);
		return client.roundtrip();
	});

	QVERIFY(result.result);
	QVERIFY(!result.kicked);
}

void TestHostileClient::inputAfterDestroy() {
	const auto result = run(
	    [](Client& client) {
		    wl_seat_get_pointer(client.seat);
		    wl_seat_get_keyboard(client.seat);
		    const auto window = client.createWindow("input");
		    client.draw(window, 8, 8);
		    return client.roundtrip();
	    },
	    [](ClientSession* session) {
		    auto* seat = Compositor::instance()->seat();
		    const QPointer<Surface> surface = session->toplevels().first()->surface();

		    seat->pointerEnter(surface, QPointF(1, 1));
		    seat->keyboardEnter(surface);
		    seat->pointerButton(surface, Qt::LeftButton, true);
		    seat->keyboardKey(surface, 30, true);
		    QVERIFY(seat->pointerFocus() == surface);

		    // Gone with a button and a key held.
		    session->kick("test");
		    QTRY_VERIFY(!surface);
		    QVERIFY(seat->pointerFocus() == nullptr);
		    QVERIFY(seat->keyboardFocus() == nullptr);
	    }
	);

	QVERIFY(result.result);
	QVERIFY(result.kicked);
}

// libwayland drops a client with an error when it next hears from it, which may be never.
void TestHostileClient::kickSilentClient() {
	std::atomic<bool> mapped = false;
	std::atomic<bool> gone = false;
	auto told = false;

	const auto result = run(
	    [&](Client& client) {
		    const auto window = client.createWindow("silent");
		    client.draw(window, 8, 8);
		    if (!client.roundtrip()) return false;
		    mapped = true;

		    for (auto i = 0; i < 10000 && !gone; i++) {
			    std::this_thread::sleep_for(std::chrono::milliseconds(1));
		    }

		    return gone.load();
	    },
	    {},
	    [&](ClientSession* session) {
		    if (!mapped || told) return;
		    told = true;
		    session->kick("test");
	    },
	    [&](ClientSession* session) {
		    QObject::connect(session, &ClientSession::disconnected, session, [&gone] { gone = true; });
	    }
	);

	QVERIFY(result.result);
	QVERIFY(result.kicked);
}

namespace {
struct PopupEvents {
	std::atomic<int> x = -1;
	std::atomic<int> y = -1;
	std::atomic<int> width = -1;
	std::atomic<int> height = -1;
	std::atomic<int> done = 0;
};

const xdg_popup_listener POPUP_LISTENER = {
    .configure =
        [](void* data, xdg_popup* /*popup*/, int32_t x, int32_t y, int32_t width, int32_t height) {
	        auto* events = static_cast<PopupEvents*>(data);
	        events->x = x;
	        events->y = y;
	        events->width = width;
	        events->height = height;
        },
    .popup_done = [](void* data, xdg_popup* /*popup*/) { static_cast<PopupEvents*>(data)->done++; },
    .repositioned = [](void* /*data*/, xdg_popup* /*popup*/, uint32_t /*token*/) {},
};

struct Popup {
	wl_surface* surface = nullptr;
	xdg_surface* xdgSurface = nullptr;
	xdg_popup* popup = nullptr;
};

// 60x40, below the left end of a rect at 10,20.
xdg_positioner* createPositioner(const Client& client, int width = 60, int height = 40) {
	auto* positioner = xdg_wm_base_create_positioner(client.wmBase);
	xdg_positioner_set_size(positioner, width, height);
	xdg_positioner_set_anchor_rect(positioner, 10, 20, 30, 10);
	xdg_positioner_set_anchor(positioner, XDG_POSITIONER_ANCHOR_BOTTOM_LEFT);
	xdg_positioner_set_gravity(positioner, XDG_POSITIONER_GRAVITY_BOTTOM_RIGHT);
	return positioner;
}

// Takes the grab if there is a serial to take it with.
Popup openPopup(
    Client& client,
    xdg_surface* parent,
    xdg_positioner* positioner,
    PopupEvents* events,
    uint32_t grabSerial = 0
) {
	static const xdg_surface_listener listener = {
	    .configure = [](void* data, xdg_surface* /*surface*/, uint32_t serial) {
		    static_cast<Client*>(data)->configureSerial = serial;
	    },
	};

	Popup made;
	made.surface = wl_compositor_create_surface(client.compositor);
	made.xdgSurface = xdg_wm_base_get_xdg_surface(client.wmBase, made.surface);
	xdg_surface_add_listener(made.xdgSurface, &listener, &client);
	made.popup = xdg_surface_get_popup(made.xdgSurface, parent, positioner);
	xdg_popup_add_listener(made.popup, &POPUP_LISTENER, events);
	if (grabSerial != 0) xdg_popup_grab(made.popup, client.seat, grabSerial);
	wl_surface_commit(made.surface);
	return made;
}

void drawPopup(const Client& client, const Popup& popup, int width, int height) {
	xdg_surface_ack_configure(popup.xdgSurface, client.configureSerial);
	wl_surface_attach(popup.surface, client.createBuffer(width, height), 0, 0);
	wl_surface_commit(popup.surface);
}
} // namespace

// Nested, parentless and excess popups are dismissed before they show.
void TestHostileClient::popups() {
	PopupEvents first;
	PopupEvents nested;
	PopupEvents orphan;
	std::array<PopupEvents, limits::MAX_POPUPS + 1> many;

	const auto result = run(
	    [&](Client& client) {
		    const auto window = client.createWindow("owner");
		    client.draw(window, 120, 80);
		    auto* positioner = createPositioner(client);

		    const auto popup = openPopup(client, window.xdgSurface, positioner, &first);
		    if (!client.roundtrip()) return false;
		    drawPopup(client, popup, 60, 40);
		    openPopup(client, popup.xdgSurface, positioner, &nested);
		    openPopup(client, nullptr, positioner, &orphan);

		    const auto second = client.createWindow("crowded");
		    for (auto& events: many) openPopup(client, second.xdgSurface, positioner, &events);
		    return client.roundtrip();
	    },
	    [&](ClientSession* session) {
		    auto* owner = session->toplevelNamed("owner");
		    QVERIFY(owner);
		    QCOMPARE(owner->popups().size(), 1);

		    auto* popup = owner->popups().first();
		    QVERIFY(popup->isMapped());
		    QVERIFY(popup->surface()->hasContent());
		    QCOMPARE(popup->placement().geometry(), QRect(10, 30, 60, 40));
		    QCOMPARE(first.x.load(), 10);
		    QCOMPARE(first.y.load(), 30);
		    QCOMPARE(first.width.load(), 60);
		    QCOMPARE(first.done.load(), 0);

		    QCOMPARE(nested.done.load(), 1);
		    QCOMPARE(orphan.done.load(), 1);
		    QCOMPARE(nested.width.load(), -1);

		    auto* crowded = session->toplevelNamed("crowded");
		    QCOMPARE(crowded->popups().size(), limits::MAX_POPUPS);
		    QCOMPARE(many.back().done.load(), 1);
		    QCOMPARE(many.front().done.load(), 0);

		    popup->dismiss();
		    popup->dismiss();
		    QVERIFY(!popup->isMapped());
		    QTRY_COMPARE(first.done.load(), 1);
	    }
	);

	QVERIFY(result.result);
	QVERIFY(!result.kicked);
	// Told once, for all the client heard until it was gone.
	QCOMPARE(first.done.load(), 1);
}

// A popup cannot cover the screen, whether by what it asks for or by what it draws.
void TestHostileClient::popupSize() {
	constexpr auto wide = limits::MAX_POPUP_AXIS * 2;
	PopupEvents huge;
	PopupEvents overdrawn;

	const auto result = run(
	    [&](Client& client) {
		    const auto window = client.createWindow("owner");
		    client.draw(window, 120, 80);

		    auto* positioner = createPositioner(client, 8000, 8000);
		    xdg_positioner_set_offset(positioner, 8000, -8000);
		    openPopup(client, window.xdgSurface, positioner, &huge);

		    const auto popup =
		        openPopup(client, window.xdgSurface, createPositioner(client), &overdrawn);
		    if (!client.roundtrip()) return false;
		    drawPopup(client, popup, wide, 8);
		    return client.roundtrip();
	    },
	    [&](ClientSession* session) {
		    constexpr auto most = QSize(limits::MAX_POPUP_AXIS, limits::MAX_POPUP_AXIS);
		    const auto popups = session->toplevels().first()->popups();
		    QCOMPARE(popups.size(), 2);
		    QCOMPARE(huge.width.load(), limits::MAX_POPUP_AXIS);
		    QCOMPARE(popups.first()->placement().size, most);
		    QCOMPARE(
		        popups.first()->placement().offset,
		        QPoint(limits::MAX_POPUP_OFFSET, -limits::MAX_POPUP_OFFSET)
		    );

		    auto item = SandboxSurface();
		    item.setPopup(popups.last(), most);
		    QVERIFY(item.isMapped());
		    QCOMPARE(
		        QSizeF(item.implicitWidth(), item.implicitHeight()),
		        QSizeF(limits::MAX_POPUP_AXIS, 8)
		    );
	    }
	);

	QVERIFY(result.result);
	QVERIFY(!result.kicked);
}

// Showing one again has the shell open another window, as a new one would.
void TestHostileClient::popupShownAgain() {
	QTest::ignoreMessage(
	    QtWarningMsg,
	    "Disconnecting sandboxed client: committing faster than frames can be shown"
	);
	PopupEvents events;

	const auto result = run([&](Client& client) {
		const auto window = client.createWindow("owner");
		client.draw(window, 120, 80);
		const auto popup = openPopup(client, window.xdgSurface, createPositioner(client), &events);

		for (auto i = 0; i < limits::MAX_COMMITS_PER_SECOND / 10; i++) {
			if (!client.roundtrip()) return false;
			drawPopup(client, popup, 60, 40);
			wl_surface_attach(popup.surface, nullptr, 0, 0);
			wl_surface_commit(popup.surface);
		}

		return client.roundtrip();
	});

	QVERIFY(!result.result);
	QVERIFY(result.kicked);
}

// A popup opened before the shell hides the client's windows may only have something to show
// after that.
void TestHostileClient::popupWhileHidden() {
	PopupEvents events;
	const QQmlEngine engine;
	auto item = SandboxSurface();
	QQmlEngine::setContextForObject(&item, engine.rootContext());

	const auto result = run(
	    [&](Client& client) {
		    const auto window = client.createWindow("owner");
		    client.draw(window, 120, 80);
		    openPopup(client, window.xdgSurface, createPositioner(client), &events);
		    return client.roundtrip();
	    },
	    [&](ClientSession* session) {
		    item.setName("owner");
		    item.setSession(session);
		    QTest::qWait(20);
		    QCOMPARE(events.done.load(), 0);

		    session->setWindowsHidden(true);
		    QTRY_COMPARE(events.done.load(), 1);
		    item.setSession(nullptr);
	    }
	);

	QVERIFY(result.result);
}

namespace {
struct Buttons {
	std::atomic<uint32_t> pressed = 0;
	std::atomic<uint32_t> released = 0;
};

// Not all fields: newer Wayland versions have more events.
const auto BUTTON_LISTENER = [] {
	wl_pointer_listener listener {};
	listener.enter = [](void*, wl_pointer*, uint32_t, wl_surface*, wl_fixed_t, wl_fixed_t) {};
	listener.leave = [](void*, wl_pointer*, uint32_t, wl_surface*) {};
	listener.motion = [](void*, wl_pointer*, uint32_t, wl_fixed_t, wl_fixed_t) {};
	listener.button =
	    [](void* data, wl_pointer*, uint32_t serial, uint32_t, uint32_t, uint32_t state) {
		    auto* buttons = static_cast<Buttons*>(data);
		    if (state == WL_POINTER_BUTTON_STATE_PRESSED) buttons->pressed = serial;
		    else buttons->released = serial;
	    };
	listener.axis = [](void*, wl_pointer*, uint32_t, uint32_t, wl_fixed_t) {};
	listener.frame = [](void*, wl_pointer*) {};
	listener.axis_source = [](void*, wl_pointer*, uint32_t) {};
	listener.axis_stop = [](void*, wl_pointer*, uint32_t, uint32_t) {};
	listener.axis_discrete = [](void*, wl_pointer*, uint32_t, int32_t) {};
	return listener;
}();
} // namespace

// Only the serial of a press the client was given lets a popup take the keyboard.
void TestHostileClient::popupGrab() {
	Buttons buttons;
	PopupEvents onPress;
	PopupEvents onRelease;
	PopupEvents forged;
	std::atomic<bool> mapped = false;
	auto clicked = false;

	const auto result = run(
	    [&](Client& client) {
		    wl_pointer_add_listener(wl_seat_get_pointer(client.seat), &BUTTON_LISTENER, &buttons);
		    const auto window = client.createWindow("owner");
		    client.draw(window, 120, 80);
		    if (!client.roundtrip()) return false;
		    mapped = true;

		    while (buttons.released == 0) {
			    if (wl_display_dispatch(client.display) == -1) return false;
		    }

		    auto* positioner = createPositioner(client);
		    openPopup(client, window.xdgSurface, positioner, &onPress, buttons.pressed);
		    openPopup(client, window.xdgSurface, positioner, &onRelease, buttons.released);
		    openPopup(client, window.xdgSurface, positioner, &forged, 4242);
		    return client.roundtrip();
	    },
	    [&](ClientSession* session) {
		    const auto popups = session->toplevels().first()->popups();
		    QCOMPARE(popups.size(), 3);
		    QCOMPARE(onPress.done.load(), 0);
		    QCOMPARE(onRelease.done.load(), 1);
		    QCOMPARE(forged.done.load(), 1);

		    for (auto* refused: {popups.at(1), popups.at(2)}) {
			    QVERIFY(!refused->wantsGrab());
			    refused->setMapped(true);
			    QVERIFY(!refused->isMapped());
		    }

		    // The press counts for the first time it is shown.
		    auto* allowed = popups.first();
		    allowed->setMapped(true);
		    QVERIFY(allowed->wantsGrab());
		    allowed->setMapped(false);
		    allowed->setMapped(true);
		    QVERIFY(!allowed->wantsGrab());
	    },
	    [&](ClientSession* session) {
		    if (!mapped || clicked) return;
		    clicked = true;

		    auto* seat = Compositor::instance()->seat();
		    auto* surface = session->toplevels().first()->surface();
		    seat->pointerEnter(surface, QPointF(1, 1));
		    seat->pointerButton(surface, Qt::LeftButton, true);
		    seat->pointerButton(surface, Qt::LeftButton, false);
	    }
	);

	QVERIFY(result.result);
	QVERIFY(!result.kicked);
}

namespace {
struct LayerEvents {
	std::atomic<uint32_t> serial = 0;
	std::atomic<int> width = -1;
	std::atomic<int> height = -1;
	std::atomic<int> configures = 0;
	std::atomic<int> closed = 0;
};

const zwlr_layer_surface_v1_listener LAYER_LISTENER = {
    .configure =
        [](void* data,
           zwlr_layer_surface_v1* /*layer*/,
           uint32_t serial,
           uint32_t width,
           uint32_t height) {
	        auto* events = static_cast<LayerEvents*>(data);
	        events->serial = serial;
	        events->width = static_cast<int>(width);
	        events->height = static_cast<int>(height);
	        events->configures++;
        },
    .closed = [](void* data,
                 zwlr_layer_surface_v1* /*layer*/) { static_cast<LayerEvents*>(data)->closed++; },
};

struct Layer {
	wl_surface* surface = nullptr;
	zwlr_layer_surface_v1* layer = nullptr;
};

// A bar along the top: 40 high, as wide as it is given.
Layer createLayer(Client& client, LayerEvents* events, const char* ns = "bar", uint32_t layer = 2) {
	Layer made;
	made.surface = wl_compositor_create_surface(client.compositor);
	made.layer = zwlr_layer_shell_v1_get_layer_surface(
	    client.layerShell,
	    made.surface,
	    client.outputs.isEmpty() ? nullptr : client.outputs.first(),
	    layer,
	    ns
	);

	zwlr_layer_surface_v1_add_listener(made.layer, &LAYER_LISTENER, events);
	zwlr_layer_surface_v1_set_size(made.layer, 0, 40);
	zwlr_layer_surface_v1_set_anchor(made.layer, 1U | 4U | 8U);
	zwlr_layer_surface_v1_set_exclusive_zone(made.layer, 40);
	zwlr_layer_surface_v1_set_margin(made.layer, 1, 2, 3, 4);
	return made;
}

// Commits, waits for a size and draws.
bool mapLayer(const Client& client, const Layer& layer, LayerEvents* events) {
	wl_surface_commit(layer.surface);
	if (!client.roundtrip()) return false;

	while (events->configures == 0 && events->closed == 0) {
		if (wl_display_dispatch(client.display) == -1) return false;
	}

	if (events->closed != 0) return true;

	zwlr_layer_surface_v1_ack_configure(layer.layer, events->serial);
	wl_surface_attach(layer.surface, client.createBuffer(events->width, events->height), 0, 0);
	wl_surface_commit(layer.surface);
	return client.roundtrip();
}

// Answers with a size, as the shell's window would.
void allowLayers(ClientSession* session) {
	session->setLayerSurfaces(true);

	QObject::connect(session, &ClientSession::layerSurfaceReady, session, [](LayerSurface* layer) {
		layer->configure(QSize(300, layer->state().size.height()));
	});
}
} // namespace

void TestHostileClient::layerSurfaces() {
	const auto screen = QGuiApplication::primaryScreen()->name();
	LayerEvents events;
	QString output;

	const auto result = run(
	    [&](Client& client) {
		    if (!client.layerShell || client.outputs.size() != QGuiApplication::screens().size()) {
			    return false;
		    }

		    output = client.lastOutputName;
		    return mapLayer(client, createLayer(client, &events, "status:bar"), &events);
	    },
	    [&](ClientSession* session) {
		    QCOMPARE(session->layers().size(), 1);
		    auto* layer = session->layers().first();
		    QVERIFY(layer->isMapped());
		    QCOMPARE(layer->surface()->size(), QSize(300, 40));
		    QCOMPARE(layer->screen(), QGuiApplication::primaryScreen());
		    QCOMPARE(layer->ns(), "status:bar");
		    QCOMPARE(layer->state().size, QSize(0, 40));
		    QCOMPARE(layer->state().anchor, 1U | 4U | 8U);
		    QCOMPARE(layer->state().exclusiveZone, 40);
		    QCOMPARE(layer->state().margins, QMargins(4, 1, 2, 3));
		    QCOMPARE(layer->state().layer, 2U);
		    QCOMPARE(session->toplevels().size(), 0);

		    // An unchanged size is not sent again.
		    layer->configure(QSize(300, 40));
		    layer->configure(QSize(500, 40));
		    QTRY_COMPARE(events.width.load(), 500);
		    QCOMPARE(events.configures.load(), 2);

		    layer->close();
		    layer->close();
		    QVERIFY(!layer->isMapped());
		    QTRY_COMPARE(events.closed.load(), 1);
	    },
	    {},
	    &allowLayers
	);

	QVERIFY(result.result);
	QVERIFY(!result.kicked);
	QCOMPARE(output, screen);
	QCOMPARE(events.closed.load(), 1);

	// Without permission: no layer shell, and a made-up output.
	const auto refused = run([&](Client& client) {
		output = client.lastOutputName;
		return client.layerShell == nullptr && client.outputs.size() == 1;
	});

	QVERIFY(refused.result);
	QCOMPARE(output, "sandbox");
}

void TestHostileClient::layerSurfaceLimits() {
	std::array<LayerEvents, limits::MAX_LAYER_SURFACES + 1> many;

	const auto result = run(
	    [&](Client& client) {
		    for (auto& events: many) {
			    if (!mapLayer(client, createLayer(client, &events), &events)) return false;
		    }

		    return client.roundtrip();
	    },
	    [&](ClientSession* session) {
		    // The one over the limit is closed without a configure.
		    QCOMPARE(session->layers().size(), limits::MAX_LAYER_SURFACES);
		    QCOMPARE(many.back().closed.load(), 1);
		    QCOMPARE(many.back().configures.load(), 0);
		    QCOMPARE(many.front().closed.load(), 0);
	    },
	    {},
	    &allowLayers
	);

	QVERIFY(result.result);
	QVERIFY(!result.kicked);

	LayerEvents odd;
	LayerEvents overlong;

	// The namespace reaches the user's compositor, so an odd one is replaced.
	const auto renamed = run(
	    [&](Client& client) {
		    const auto name = std::string(200, 'a');
		    return mapLayer(client, createLayer(client, &odd, "evil name; rm -rf"), &odd)
		        && mapLayer(client, createLayer(client, &overlong, name.c_str()), &overlong);
	    },
	    [&](ClientSession* session) {
		    QCOMPARE(session->layers().size(), 2);
		    for (const auto* layer: session->layers()) QCOMPARE(layer->ns(), "plugin");
	    },
	    {},
	    &allowLayers
	);

	QVERIFY(renamed.result);
}

void TestHostileClient::protocolErrors_data() {
	QTest::addColumn<int>("error");
	QTest::addColumn<ClientBody>("body");

	const auto row = [](const char* name, int error, const ClientBody& body) {
		QTest::newRow(name) << error << body;
	};

	row("window buffer before configure", XDG_SURFACE_ERROR_UNCONFIGURED_BUFFER, [](Client& client) {
		auto* surface = wl_compositor_create_surface(client.compositor);
		xdg_surface_get_toplevel(xdg_wm_base_get_xdg_surface(client.wmBase, surface));
		wl_surface_attach(surface, client.createBuffer(16, 16), 0, 0);
		wl_surface_commit(surface);
		return client.roundtrip();
	});

	// Reading from it could make the shell wait.
	row("pool that is not memory", WL_SHM_ERROR_INVALID_FD, [](Client& client) {
		const auto fd = open("/dev/zero", O_RDWR | O_CLOEXEC);
		wl_shm_create_pool(client.shm, fd, 4096);
		close(fd);
		return client.roundtrip();
	});

	row("buffer larger than its pool", WL_SHM_ERROR_INVALID_STRIDE, [](Client& client) {
		const auto fd = memfd_create("small", MFD_CLOEXEC);
		auto* pool = wl_shm_create_pool(client.shm, fd, 4096);
		wl_shm_pool_create_buffer(pool, 4, 32, 32, 128, WL_SHM_FORMAT_ARGB8888);
		close(fd);
		return client.roundtrip();
	});

	row("xdg_surface before its toplevel", XDG_SURFACE_ERROR_DEFUNCT_ROLE_OBJECT, [](Client& client) {
		xdg_surface_destroy(client.createWindow("window").xdgSurface);
		return client.roundtrip();
	});

	row("popup without a size", XDG_WM_BASE_ERROR_INVALID_POSITIONER, [](Client& client) {
		static PopupEvents events;
		const auto window = client.createWindow("owner");
		auto* positioner = xdg_wm_base_create_positioner(client.wmBase);
		xdg_positioner_set_anchor_rect(positioner, 10, 20, 30, 10);
		openPopup(client, window.xdgSurface, positioner, &events);
		return client.roundtrip();
	});

	static LayerEvents events;

	row("layer buffer before configure",
	    ZWLR_LAYER_SURFACE_V1_ERROR_INVALID_SURFACE_STATE,
	    [](Client& client) {
		    const auto layer = createLayer(client, &events);
		    wl_surface_attach(layer.surface, client.createBuffer(64, 40), 0, 0);
		    wl_surface_commit(layer.surface);
		    return client.roundtrip();
	    });

	row("layer without a width", ZWLR_LAYER_SURFACE_V1_ERROR_INVALID_SIZE, [](Client& client) {
		const auto layer = createLayer(client, &events);
		zwlr_layer_surface_v1_set_anchor(layer.layer, 1);
		wl_surface_commit(layer.surface);
		return client.roundtrip();
	});

	row("anchor", ZWLR_LAYER_SURFACE_V1_ERROR_INVALID_ANCHOR, [](Client& client) {
		zwlr_layer_surface_v1_set_anchor(createLayer(client, &events).layer, 64);
		return client.roundtrip();
	});

	row("layer", ZWLR_LAYER_SHELL_V1_ERROR_INVALID_LAYER, [](Client& client) {
		createLayer(client, &events, "bar", 9);
		return client.roundtrip();
	});

	row("keyboard interactivity",
	    ZWLR_LAYER_SURFACE_V1_ERROR_INVALID_KEYBOARD_INTERACTIVITY,
	    [](Client& client) {
		    const auto layer = createLayer(client, &events);
		    zwlr_layer_surface_v1_set_keyboard_interactivity(layer.layer, 7);
		    return client.roundtrip();
	    });

	row("layer on a window", ZWLR_LAYER_SHELL_V1_ERROR_ROLE, [](Client& client) {
		auto* surface = client.createWindow("taken").surface;
		zwlr_layer_shell_v1_get_layer_surface(client.layerShell, surface, nullptr, 2, "x");
		return client.roundtrip();
	});
}

void TestHostileClient::protocolErrors() {
	QFETCH(const int, error);
	QFETCH(const ClientBody, body);
	const auto result = run(body, {}, {}, &allowLayers);
	QVERIFY(!result.result);
	QVERIFY(result.kicked);
	QCOMPARE(result.error, error);
}

void TestHostileClient::layerSurfaceTeardown() {
	LayerEvents first;
	LayerEvents second;
	LayerEvents third;
	PopupEvents menu;
	std::atomic<int> announced = 0;

	const auto result = run(
	    [&](Client& client) {
		    // The surface before the layer.
		    const auto one = createLayer(client, &first);
		    if (!mapLayer(client, one, &first)) return false;
		    wl_surface_destroy(one.surface);
		    zwlr_layer_surface_v1_set_size(one.layer, 10, 10);
		    zwlr_layer_surface_v1_destroy(one.layer);
		    if (!client.roundtrip()) return false;

		    // Unmapped and mapped again, which needs a new configure.
		    const auto two = createLayer(client, &second);
		    if (!mapLayer(client, two, &second)) return false;
		    wl_surface_attach(two.surface, nullptr, 0, 0);
		    wl_surface_commit(two.surface);
		    if (!client.roundtrip()) return false;
		    second.configures = 0;
		    if (!mapLayer(client, two, &second)) return false;

		    // A popup without a parent joins a layer before its first commit.
		    auto* surface = wl_compositor_create_surface(client.compositor);
		    auto* xdgSurface = xdg_wm_base_get_xdg_surface(client.wmBase, surface);
		    auto* popup = xdg_surface_get_popup(xdgSurface, nullptr, createPositioner(client));
		    xdg_popup_add_listener(popup, &POPUP_LISTENER, &menu);
		    zwlr_layer_surface_v1_get_popup(two.layer, popup);
		    wl_surface_commit(surface);
		    if (!client.roundtrip()) return false;

		    const auto three = createLayer(client, &third);
		    if (!mapLayer(client, three, &third)) return false;
		    return client.roundtrip();
	    },
	    [&](ClientSession* session) {
		    QCOMPARE(session->layers().size(), 2);
		    QCOMPARE(announced.load(), 4);

		    auto* shown = session->layers().at(0);
		    QVERIFY(shown->isMapped());
		    QCOMPARE(shown->popupSet()->list().size(), 1);
		    QCOMPARE(menu.done.load(), 0);
		    QCOMPARE(menu.width.load(), 60);

		    auto* last = session->layers().at(1);
		    last->close();
		    QTRY_COMPARE(third.closed.load(), 1);
	    },
	    {},
	    [&](ClientSession* session) {
		    allowLayers(session);

		    QObject::connect(session, &ClientSession::layerSurfaceReady, session, [&announced] {
			    announced++;
		    });
	    }
	);

	QVERIFY(result.result);
	QVERIFY(!result.kicked);

	// Requests on their way when the shell closes a layer are no errors, and show nothing.
	LayerEvents closed;
	std::atomic<bool> closedByShell = false;
	std::atomic<bool> mappedAfter = true;

	const auto after = run(
	    [&](Client& client) {
		    const auto layer = createLayer(client, &closed);
		    if (!mapLayer(client, layer, &closed)) return false;

		    while (closed.closed == 0) {
			    if (wl_display_dispatch(client.display) == -1) return false;
		    }

		    zwlr_layer_surface_v1_set_size(layer.layer, 0, 0);
		    zwlr_layer_surface_v1_set_anchor(layer.layer, 0);
		    wl_surface_attach(layer.surface, client.createBuffer(32, 32), 0, 0);
		    wl_surface_commit(layer.surface);
		    zwlr_layer_surface_v1_ack_configure(layer.layer, 12345);
		    wl_surface_attach(layer.surface, nullptr, 0, 0);
		    wl_surface_commit(layer.surface);
		    wl_surface_commit(layer.surface);
		    return client.roundtrip();
	    },
	    [&](ClientSession* session) {
		    QCOMPARE(session->layers().size(), 1);
		    mappedAfter = session->layers().first()->isMapped();
	    },
	    [&](ClientSession* session) {
		    if (closedByShell || session->layers().isEmpty()) return;
		    auto* layer = session->layers().first();
		    if (!layer->isMapped()) return;
		    closedByShell = true;
		    layer->close();
	    },
	    &allowLayers
	);

	QVERIFY(after.result);
	QVERIFY(!after.kicked);
	QVERIFY(!mappedAfter);
	QCOMPARE(closed.closed.load(), 1);
}

namespace {
struct Transfers {
	std::atomic<int> cancelled = 0;
	// What the client was asked to write its copy to.
	int out = -1;
	wl_data_offer* offer = nullptr;
};

const wl_data_source_listener SOURCE_LISTENER = {
    .target = [](void*, wl_data_source*, const char*) {},
    .send =
        [](void* data, wl_data_source*, const char*, int32_t fd) {
	        static_cast<Transfers*>(data)->out = fd;
        },
    .cancelled = [](void* data, wl_data_source*) { static_cast<Transfers*>(data)->cancelled++; },
    .dnd_drop_performed = [](void*, wl_data_source*) {},
    .dnd_finished = [](void*, wl_data_source*) {},
    .action = [](void*, wl_data_source*, uint32_t) {},
};

const wl_data_device_listener DEVICE_LISTENER = {
    .data_offer = [](void*, wl_data_device*, wl_data_offer*) {},
    .enter =
        [](void*, wl_data_device*, uint32_t, wl_surface*, wl_fixed_t, wl_fixed_t, wl_data_offer*) {
        },
    .leave = [](void*, wl_data_device*) {},
    .motion = [](void*, wl_data_device*, uint32_t, wl_fixed_t, wl_fixed_t) {},
    .drop = [](void*, wl_data_device*) {},
    .selection =
        [](void* data, wl_data_device*, wl_data_offer* offer) {
	        if (offer) static_cast<Transfers*>(data)->offer = offer;
        },
};

// Until the shell let go of the other end, and false if it did not in time.
bool letGo(int fd) {
	pollfd end = {.fd = fd, .events = 0, .revents = 0};
	const auto gone = poll(&end, 1, 6000) == 1;
	close(fd);
	return gone;
}

bool dispatchUntil(const Client& client, const std::function<bool()>& done) {
	while (!done()) {
		if (wl_display_dispatch(client.display) == -1) return false;
	}

	return true;
}

// Opens a window and waits for the click that clickAndPaste makes in it.
bool pressed(Client& client, Buttons& buttons) {
	wl_pointer_add_listener(wl_seat_get_pointer(client.seat), &BUTTON_LISTENER, &buttons);
	client.draw(client.createWindow("window"), 16, 16);
	return dispatchUntil(client, [&] { return buttons.released != 0; });
}

// False as long as the client has no window for it.
bool clickAndPaste(ClientSession* session) {
	if (session->toplevels().isEmpty()) return false;
	auto* surface = session->toplevels().first()->surface();
	if (!surface->hasContent()) return false;

	auto* seat = Compositor::instance()->seat();
	seat->pointerEnter(surface, QPointF(1, 1));
	seat->pointerButton(surface, Qt::LeftButton, true);
	seat->pointerButton(surface, Qt::LeftButton, false);
	seat->keyboardEnter(surface);
	seat->keyboardKey(surface, 47, true, true);
	seat->keyboardKey(surface, 47, false);
	return true;
}
} // namespace

void TestHostileClient::clipboardPipes_data() {
	QTest::addColumn<ClientBody>("body");

	const auto copy = [](Client& client, Transfers& transfers, uint32_t serial) {
		auto* source = wl_data_device_manager_create_data_source(client.dataDevices);
		wl_data_source_add_listener(source, &SOURCE_LISTENER, &transfers);
		wl_data_source_offer(source, "text/plain");
		auto* device = wl_data_device_manager_get_data_device(client.dataDevices, client.seat);
		wl_data_device_set_selection(device, source, serial);
		const auto cancelled = transfers.cancelled.load();

		return dispatchUntil(client, [&] {
			return transfers.out != -1 || transfers.cancelled != cancelled;
		});
	};

	const ClientBody neverFinishes = [=](Client& client) {
		Buttons buttons;
		Transfers transfers;
		if (!pressed(client, buttons)) return false;

		// Not a serial the client was given.
		if (!copy(client, transfers, buttons.pressed + 1000)) return false;
		if (transfers.cancelled != 1 || transfers.out != -1) return false;

		if (!copy(client, transfers, buttons.pressed) || transfers.out == -1) return false;
		return write(transfers.out, "half", 4) == 4 && letGo(transfers.out);
	};

	const ClientBody neverStops = [=](Client& client) {
		Buttons buttons;
		Transfers transfers;
		if (!pressed(client, buttons)) return false;
		if (!copy(client, transfers, buttons.released) || transfers.out == -1) return false;

		const std::array<char, 4096> text {'x'};
		for (auto i = 0; i < 100; i++) {
			if (write(transfers.out, text.data(), text.size()) == -1) return letGo(transfers.out);
		}

		return false;
	};

	// The pipe stays one that a write waits on, whatever the shell sets on it.
	const ClientBody neverReads = [](Client& client) {
		Buttons buttons;
		Transfers transfers;
		auto* device = wl_data_device_manager_get_data_device(client.dataDevices, client.seat);
		wl_data_device_add_listener(device, &DEVICE_LISTENER, &transfers);
		if (!pressed(client, buttons)) return false;
		if (!dispatchUntil(client, [&] { return transfers.offer != nullptr; })) return false;

		std::array<int, 2> pipe {};
		if (pipe2(pipe.data(), O_CLOEXEC) == -1) return false;
		wl_data_offer_receive(transfers.offer, "text/plain", pipe.at(1));
		close(pipe.at(1));
		// Not a round trip, which a shell that waits for this client never answers.
		return wl_display_flush(client.display) != -1 && letGo(pipe.at(0));
	};

	QTest::newRow("never finishes what it copied") << neverFinishes;
	QTest::newRow("writes without end") << neverStops;
	QTest::newRow("never reads what is pasted") << neverReads;
}

// The shell neither waits for a client nor keeps a file open for it for long.
void TestHostileClient::clipboardPipes() {
	QFETCH(const ClientBody, body);
	QGuiApplication::clipboard()->setText(QString(500000, 'x'));
	const auto clear = qScopeGuard([] { QGuiApplication::clipboard()->clear(); });

	auto copies = 0;
	auto given = false;
	qint64 longest = 0;
	QElapsedTimer turn;

	const auto result = run(
	    body,
	    {},
	    [&](ClientSession* session) {
		    if (turn.isValid()) longest = std::max(longest, turn.elapsed());
		    turn.start();

		    given = given || clickAndPaste(session);
	    },
	    [&](ClientSession* session) {
		    QObject::connect(session, &ClientSession::textCopied, session, [&] { copies++; });
	    }
	);

	QVERIFY(result.result);
	QVERIFY(!result.kicked);
	QCOMPARE(copies, 0);
	QVERIFY2(longest < 1000, qPrintable(QString::number(longest)));
}

// A client that keeps the offer gets what was on the clipboard at that key, and only for a while.
void TestHostileClient::pasteOffer() {
	QGuiApplication::clipboard()->setText("pasted");
	const auto clear = qScopeGuard([] { QGuiApplication::clipboard()->clear(); });
	std::array<std::string, 3> reads;
	std::atomic<bool> readOnce = false;
	std::atomic<bool> copiedNext = false;
	auto given = false;

	const auto result = run(
	    [&](Client& client) {
		    Buttons buttons;
		    Transfers transfers;
		    auto* device = wl_data_device_manager_get_data_device(client.dataDevices, client.seat);
		    wl_data_device_add_listener(device, &DEVICE_LISTENER, &transfers);
		    if (!pressed(client, buttons)) return false;
		    if (!dispatchUntil(client, [&] { return transfers.offer != nullptr; })) return false;

		    const auto readOffer = [&]() -> std::string {
			    std::array<int, 2> pipe {};
			    if (pipe2(pipe.data(), O_CLOEXEC) == -1) return "no pipe";
			    wl_data_offer_receive(transfers.offer, "text/plain", pipe.at(1));
			    close(pipe.at(1));
			    if (!client.roundtrip()) return "disconnected";
			    std::array<char, 64> text {};
			    const auto count = read(pipe.at(0), text.data(), text.size());
			    close(pipe.at(0));
			    return {text.data(), static_cast<size_t>(std::max<ssize_t>(count, 0))};
		    };

		    reads.at(0) = readOffer();
		    readOnce = true;
		    while (!copiedNext) std::this_thread::sleep_for(std::chrono::milliseconds(1));
		    reads.at(1) = readOffer();
		    std::this_thread::sleep_for(std::chrono::milliseconds(2500));
		    reads.at(2) = readOffer();
		    return true;
	    },
	    {},
	    [&](ClientSession* session) {
		    given = given || clickAndPaste(session);
		    if (!readOnce || copiedNext) return;
		    QGuiApplication::clipboard()->setText("copied next");
		    copiedNext = true;
	    }
	);

	QVERIFY(result.result);
	QCOMPARE(reads.at(0), "pasted");
	QCOMPARE(reads.at(1), "pasted");
	QCOMPARE(reads.at(2), "");
}

// The app id at the first map decides if a toplevel floats or is shown by its name.
void TestHostileClient::floatingToplevels() {
	const auto result = run(
	    [](Client& client) {
		    const auto named = client.createWindow("slot");
		    xdg_toplevel_set_app_id(named.toplevel, "dux.sandbox.surface");
		    client.draw(named, 64, 32);

		    const auto own = client.createWindow("own");
		    xdg_toplevel_set_app_id(own.toplevel, "org.example.app");
		    xdg_toplevel_set_min_size(own.toplevel, -5, 100000);
		    xdg_toplevel_set_max_size(own.toplevel, 300, 200);
		    client.draw(own, 64, 32);

		    const auto late = client.createWindow("late");
		    client.draw(late, 64, 32);
		    if (!client.roundtrip()) return false;
		    xdg_toplevel_set_app_id(late.toplevel, "org.example.app");
		    xdg_toplevel_set_app_id(own.toplevel, "dux.sandbox.surface");
		    return client.roundtrip();
	    },
	    [](ClientSession* session) {
		    QCOMPARE(session->toplevels().size(), 3);
		    QVERIFY(session->toplevelNamed("slot") != nullptr);
		    QVERIFY(!session->toplevelNamed("slot")->isFloating());
		    QVERIFY(session->toplevelNamed("late") != nullptr);
		    QVERIFY(session->toplevelNamed("own") == nullptr);

		    auto* own = session->toplevels().at(1);
		    QCOMPARE(own->title(), "own");
		    QVERIFY(own->isFloating());
		    QCOMPARE(own->minimumSize(), QSize(0, limits::MAX_BUFFER_AXIS));
		    QCOMPARE(own->maximumSize(), QSize(300, 200));
	    }
	);

	QVERIFY(result.result);
	QVERIFY(!result.kicked);
}

int main(int argc, char** argv) {
	qputenv("QT_QPA_PLATFORM", "offscreen");
	const PrivateHome home;
	const QGuiApplication app(argc, argv);
	TestHostileClient test;
	return QTest::qExec(&test, argc, argv);
}
