#include "dmabuf.hpp"
#include <array>
#include <atomic>
#include <cerrno>
#include <chrono>
#include <cstdint>
#include <cstring>
#include <functional>
#include <initializer_list>
#include <thread>
#include <utility>

#include <drm_fourcc.h>
#include <fcntl.h>
#include <linux/udmabuf.h>
#include <qbytearray.h>
#include <qcolor.h>
#include <qguiapplication.h>
#include <qimage.h>
#include <qlogging.h>
#include <qoffscreensurface.h>
#include <qopenglcontext.h>
#include <qopenglfunctions.h>
#include <qquickitem.h>
#include <qquickwindow.h>
#include <qscopeguard.h>
#include <qtclasshelpermacros.h>
#include <qtenvironmentvariables.h>
#include <qtestcase.h>
#include <qtestdata.h>
#include <qtestsupport_core.h>
#include <qtestsupport_gui.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/types.h>
#include <unistd.h>
#include <wayland-client-core.h>
#include <wayland-client-protocol.h>
#include <wayland-linux-dmabuf-v1-client-protocol.h>
#include <wayland-xdg-shell-client-protocol.h>

#include "../compositor.hpp"
#include "../surfaceitem.hpp"
#include "../xdgshell.hpp"
#include "support.hpp"

using namespace qs::sandbox;

namespace {

constexpr int WIDTH = 64;
constexpr int HEIGHT = 64;

// A dmabuf of one color, backed by plain memory. -1 if this system cannot make one.
int coloredDmabuf(uint32_t argb, int width = WIDTH, int height = HEIGHT) {
	const auto size = static_cast<off_t>(width) * height * 4;
	const auto memfd = memfd_create("dmabuf-test", MFD_ALLOW_SEALING | MFD_CLOEXEC);
	if (memfd == -1) return -1;
	const auto closeMemfd = qScopeGuard([memfd] { close(memfd); });
	if (ftruncate(memfd, size) != 0) return -1;

	auto* pixels = static_cast<uint32_t*>(mmap(nullptr, size, PROT_WRITE, MAP_SHARED, memfd, 0));
	if (pixels == MAP_FAILED) return -1;
	for (auto i = 0; i != width * height; i++) pixels[i] = argb; // NOLINT
	munmap(pixels, size);

	if (fcntl(memfd, F_ADD_SEALS, F_SEAL_SHRINK) != 0) return -1;

	const auto device = open("/dev/udmabuf", O_RDWR | O_CLOEXEC);
	if (device == -1) return -1;

	udmabuf_create request = {};
	request.memfd = static_cast<uint32_t>(memfd);
	request.flags = UDMABUF_FLAGS_CLOEXEC;
	request.size = static_cast<uint64_t>(size);

	const auto dmabuf = ioctl(device, UDMABUF_CREATE, &request);
	close(device);
	return dmabuf;
}

struct Client {
	wl_display* display = nullptr;
	wl_compositor* compositor = nullptr;
	xdg_wm_base* wmBase = nullptr;
	zwp_linux_dmabuf_v1* dmabuf = nullptr;
	uint32_t configureSerial = 0;

	[[nodiscard]] bool roundtrip() const { return wl_display_roundtrip(this->display) != -1; }

	struct Plane {
		int fd = -1;
		uint32_t index = 0;
		uint32_t offset = 0;
		uint32_t stride = WIDTH * 4;
		uint64_t modifier = DRM_FORMAT_MOD_LINEAR;
	};

	// Takes the planes' descriptors.
	[[nodiscard]] wl_buffer* createBuffer(
	    std::initializer_list<Plane> planes,
	    int width = WIDTH,
	    int height = HEIGHT,
	    uint32_t format = DRM_FORMAT_ARGB8888
	) const {
		auto* params = zwp_linux_dmabuf_v1_create_params(this->dmabuf);

		for (const auto& plane: planes) {
			zwp_linux_buffer_params_v1_add(
			    params,
			    plane.fd,
			    plane.index,
			    plane.offset,
			    plane.stride,
			    plane.modifier >> 32U,
			    plane.modifier & 0xffffffff
			);
			close(plane.fd);
		}

		auto* buffer = zwp_linux_buffer_params_v1_create_immed(params, width, height, format, 0);
		zwp_linux_buffer_params_v1_destroy(params);
		return buffer;
	}

	[[nodiscard]] wl_buffer* createColored(uint32_t argb) const {
		return this->createBuffer({{.fd = coloredDmabuf(argb)}});
	}

	// A toplevel that has acknowledged its first configure.
	[[nodiscard]] wl_surface* createWindow(const char* title) {
		static const xdg_surface_listener listener = {
		    .configure = [](void* data, xdg_surface* /*surface*/, uint32_t serial) {
			    static_cast<Client*>(data)->configureSerial = serial;
		    },
		};

		auto* surface = wl_compositor_create_surface(this->compositor);
		auto* xdgSurface = xdg_wm_base_get_xdg_surface(this->wmBase, surface);
		xdg_surface_add_listener(xdgSurface, &listener, this);
		xdg_toplevel_set_title(xdg_surface_get_toplevel(xdgSurface), title);
		wl_surface_commit(surface);
		(void) this->roundtrip();
		xdg_surface_ack_configure(xdgSurface, this->configureSerial);
		return surface;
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
	} else if (strcmp(interface, "xdg_wm_base") == 0) {
		client->wmBase =
		    static_cast<xdg_wm_base*>(wl_registry_bind(registry, name, &xdg_wm_base_interface, 1));
	} else if (strcmp(interface, "zwp_linux_dmabuf_v1") == 0) {
		client->dmabuf = static_cast<zwp_linux_dmabuf_v1*>(
		    wl_registry_bind(registry, name, &zwp_linux_dmabuf_v1_interface, 3)
		);
	}
}

// Runs a client on its own thread against a new session.
class Worker {
public:
	explicit Worker(bool gpu, std::function<void(Client&, Worker&)> body) {
		std::array<int, 2> fds {};

		if (socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0, fds.data()) != 0) {
			qFatal("socketpair failed");
		}

		this->session = ClientSession::create(fds.at(0), qApp);
		this->session->setGpu(gpu);

		this->thread = std::thread([this, fd = fds.at(1), body = std::move(body)] {
			Client client;
			client.display = wl_display_connect_to_fd(fd);

			static const wl_registry_listener listener = {
			    .global = &onGlobal,
			    .global_remove = [](void* /*data*/, wl_registry* /*registry*/, uint32_t /*name*/) {},
			};

			wl_registry_add_listener(wl_display_get_registry(client.display), &listener, &client);
			wl_display_roundtrip(client.display);
			body(client, *this);
			wl_display_flush(client.display);

			if (wl_display_get_error(client.display) == EPROTO) {
				this->error =
				    static_cast<int>(wl_display_get_protocol_error(client.display, nullptr, nullptr));
			}

			this->done = true;

			while (wl_display_dispatch(client.display) != -1) {}
			wl_display_disconnect(client.display);
		});
	}

	~Worker() {
		delete this->session;
		Compositor::instance()->scheduleFlush();
		QTest::qWait(0);
		this->thread.join();
	}

	Q_DISABLE_COPY_MOVE(Worker);

	// For the client: waits for the test to say go, or to be over.
	void waitForStep(const Client& client, int step) const {
		while (this->step < step && client.roundtrip()) {
			std::this_thread::sleep_for(std::chrono::milliseconds(1));
		}
	}

	ClientSession* session = nullptr;
	std::atomic<int> step = 0;
	std::atomic<bool> done = false;
	std::atomic<bool> hasDmabuf = false;
	// The protocol error the client was disconnected with.
	std::atomic<int> error = -1;
	std::atomic<int> released = 0;

private:
	std::thread thread;
};

QColor pixel(QQuickWindow* window, int x, int y) {
	const auto image = window->grabWindow();
	const auto scale = window->effectiveDevicePixelRatio();
	return image.pixelColor(static_cast<int>((x + 0.5) * scale), static_cast<int>((y + 0.5) * scale));
}

} // namespace

void TestDmabuf::initTestCase() {
	const auto probe = coloredDmabuf(0xff000000);
	if (probe == -1) QSKIP("This system cannot make a dmabuf from memory (/dev/udmabuf).");
	close(probe);

	// Any device will do for clients that bring their own buffers.
	if (Compositor::instance()->gpuRenderNode().isEmpty()) QSKIP("No dmabuf support in this build.");

	this->window = new QQuickWindow();
	this->window->resize(200, 200);
	this->window->setColor(QColor("#0000ff"));
	this->window->show();
	QVERIFY(QTest::qWaitForWindowExposed(this->window));

	// NVIDIA's driver only samples its own memory: these buffers come out black.
	QOpenGLContext context;
	QOffscreenSurface offscreen;
	offscreen.create();

	if (context.create() && context.makeCurrent(&offscreen)) {
		// NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast, misc-include-cleaner)
		const auto* text = reinterpret_cast<const char*>(context.functions()->glGetString(GL_VENDOR));
		const auto vendor = QByteArray(text);
		context.doneCurrent();
		if (vendor.contains("NVIDIA"))
			QSKIP("NVIDIA's driver does not sample a dmabuf made from memory.");
	}
}

void TestDmabuf::cleanupTestCase() { delete this->window; }

void TestDmabuf::rendersBuffer() {
	auto worker = Worker(true, [](Client& client, Worker& self) {
		self.hasDmabuf = client.dmabuf != nullptr;
		if (!client.dmabuf) return;

		auto* surface = client.createWindow("gpu");
		wl_surface_attach(surface, client.createColored(0xffff0000), 0, 0);
		wl_surface_commit(surface);
		(void) client.roundtrip();

		// Half green, premultiplied.
		self.waitForStep(client, 1);
		wl_surface_attach(surface, client.createColored(0x80008000), 0, 0);
		wl_surface_commit(surface);
		(void) client.roundtrip();
	});

	auto item = SandboxSurface(this->window->contentItem());
	item.setPosition(QPointF(20, 30));
	item.setName("gpu");
	item.setSession(worker.session);

	QTRY_VERIFY(item.isMapped());
	QVERIFY(worker.hasDmabuf);
	QVERIFY(worker.session->toplevels().first()->surface()->dmabuf() != nullptr);
	QCOMPARE(item.surfaceSize(), QSize(WIDTH, HEIGHT));

	QTRY_COMPARE(pixel(this->window, 20 + 32, 30 + 32), QColor("#ff0000"));
	QCOMPARE(pixel(this->window, 20 + WIDTH - 1, 30 + HEIGHT - 1), QColor("#ff0000"));
	QCOMPARE(pixel(this->window, 20 + WIDTH + 1, 30 + 32), QColor("#0000ff"));

	worker.step = 1;
	// Over the blue window.
	QTRY_COMPARE(pixel(this->window, 20 + 32, 30 + 32), QColor(0, 0x80, 0x7f));
	QVERIFY(worker.session->client());

	// An item smaller than the buffer crops it.
	item.setSize(QSizeF(32, 32));
	QTRY_COMPARE(pixel(this->window, 20 + 48, 30 + 48), QColor("#0000ff"));
	QCOMPARE(pixel(this->window, 20 + 16, 30 + 16), QColor(0, 0x80, 0x7f));
}

void TestDmabuf::releaseWhenUnused_data() {
	QTest::addColumn<bool>("replaced");
	QTest::newRow("replaced") << true;
	QTest::newRow("window hidden by the worker") << false;
}

void TestDmabuf::releaseWhenUnused() {
	QFETCH(const bool, replaced);

	auto worker = Worker(true, [replaced](Client& client, Worker& self) {
		static const wl_buffer_listener listener = {
		    .release = [](void* data, wl_buffer* /*buffer*/) {
			    static_cast<Worker*>(data)->released++;
		    },
		};

		auto* surface = client.createWindow("gpu");
		auto* first = client.createColored(0xffff0000);
		wl_buffer_add_listener(first, &listener, &self);
		wl_surface_attach(surface, first, 0, 0);
		wl_surface_commit(surface);
		(void) client.roundtrip();

		self.waitForStep(client, 1);
		wl_surface_attach(surface, replaced ? client.createColored(0xff00ff00) : nullptr, 0, 0);
		wl_surface_commit(surface);
		(void) client.roundtrip();
	});

	auto item = SandboxSurface(this->window->contentItem());
	item.setName("gpu");
	item.setSession(worker.session);

	QTRY_COMPARE(pixel(this->window, 10, 10), QColor("#ff0000"));
	// The client would hear of a release in this time.
	QTest::qWait(50);
	QCOMPARE(worker.released.load(), 0);

	worker.step = 1;
	QTRY_COMPARE(pixel(this->window, 10, 10), QColor(replaced ? "#00ff00" : "#0000ff"));
	QTRY_COMPARE(worker.released.load(), 1);
}

using MakeBuffer = std::function<wl_buffer*(const Client&)>;

void TestDmabuf::invalidBuffers_data() {
	QTest::addColumn<int>("error");
	QTest::addColumn<MakeBuffer>("make");

	const auto row = [](const char* name, int error, const MakeBuffer& make) {
		QTest::newRow(name) << error << make;
	};

	row("format", ZWP_LINUX_BUFFER_PARAMS_V1_ERROR_INVALID_FORMAT, [](const Client& client) {
		return client.createBuffer({{.fd = coloredDmabuf(0)}}, WIDTH, HEIGHT, DRM_FORMAT_NV12);
	});

	row("past the end", ZWP_LINUX_BUFFER_PARAMS_V1_ERROR_OUT_OF_BOUNDS, [](const Client& client) {
		return client.createBuffer({{.fd = coloredDmabuf(0)}}, WIDTH, HEIGHT * 4);
	});

	row("short stride", ZWP_LINUX_BUFFER_PARAMS_V1_ERROR_OUT_OF_BOUNDS, [](const Client& client) {
		return client.createBuffer({{.fd = coloredDmabuf(0), .stride = WIDTH * 2}});
	});

	row("too wide", ZWP_LINUX_BUFFER_PARAMS_V1_ERROR_INVALID_DIMENSIONS, [](const Client& client) {
		constexpr auto width = limits::MAX_BUFFER_AXIS + 1;
		return client.createBuffer({{.fd = coloredDmabuf(0), .stride = width * 4}}, width, 1);
	});

	row("not a dmabuf", ZWP_LINUX_BUFFER_PARAMS_V1_ERROR_OUT_OF_BOUNDS, [](const Client& client) {
		return client.createBuffer({{.fd = open("/dev/null", O_RDWR)}});
	});

	// Each is a file the shell holds open.
	row("too many", WL_DISPLAY_ERROR_IMPLEMENTATION, [](const Client& client) {
		for (auto i = 0; i < limits::MAX_BUFFER_FDS; i++) (void) client.createColored(0);
		return client.createColored(0);
	});

	row("no first plane", ZWP_LINUX_BUFFER_PARAMS_V1_ERROR_INCOMPLETE, [](const Client& client) {
		return client.createBuffer({{.fd = coloredDmabuf(0), .index = 1}});
	});

	row("second plane past the end",
	    ZWP_LINUX_BUFFER_PARAMS_V1_ERROR_OUT_OF_BOUNDS,
	    [](const Client& client) {
		    return client.createBuffer({
		        {.fd = coloredDmabuf(0)},
		        {.fd = coloredDmabuf(0), .index = 1, .offset = WIDTH * HEIGHT * 64},
		    });
	    });

	row("second plane not a dmabuf",
	    ZWP_LINUX_BUFFER_PARAMS_V1_ERROR_OUT_OF_BOUNDS,
	    [](const Client& client) {
		    return client.createBuffer({
		        {.fd = coloredDmabuf(0)},
		        {.fd = open("/dev/null", O_RDWR), .index = 1},
		    });
	    });

	row("mixed modifiers", ZWP_LINUX_BUFFER_PARAMS_V1_ERROR_INVALID_FORMAT, [](const Client& client) {
		return client.createBuffer({
		    {.fd = coloredDmabuf(0)},
		    {.fd = coloredDmabuf(0), .index = 1, .modifier = DRM_FORMAT_MOD_INVALID},
		});
	});

	row("plane index", ZWP_LINUX_BUFFER_PARAMS_V1_ERROR_PLANE_IDX, [](const Client& client) {
		return client.createBuffer({{.fd = coloredDmabuf(0), .index = 4}});
	});
}

void TestDmabuf::invalidBuffers() {
	QFETCH(const int, error);
	QFETCH(const MakeBuffer, make);

	auto worker = Worker(true, [&](Client& client, Worker& /*self*/) {
		auto* surface = client.createWindow("bad");
		wl_surface_attach(surface, make(client), 0, 0);
		wl_surface_commit(surface);
		(void) client.roundtrip();
	});

	QTRY_VERIFY(worker.done);
	QCOMPARE(worker.error.load(), error);
	QVERIFY(worker.session->client() == nullptr);
}

void TestDmabuf::hiddenWithoutGpu() {
	auto worker = Worker(false, [](Client& client, Worker& self) {
		self.hasDmabuf = client.dmabuf != nullptr;
	});
	QTRY_VERIFY(worker.done);
	QVERIFY(!worker.hasDmabuf);
}

// The compressed modifiers of radeonsi have a second plane.
void TestDmabuf::multiPlaneBuffer() {
	auto worker = Worker(true, [](Client& client, Worker& /*self*/) {
		auto* buffer = client.createBuffer({
		    {.fd = coloredDmabuf(0xffff0000)},
		    {.fd = coloredDmabuf(0), .index = 1},
		});
		(void) client.roundtrip();
		wl_buffer_destroy(buffer);
		(void) client.roundtrip();
	});

	QTRY_VERIFY(worker.done);
	QCOMPARE(worker.error.load(), -1);
	QVERIFY(worker.session->client() != nullptr);
}

// The library's replacement of wl_proxy_get_listener needs this. The launcher does it for a shell.
void installWlProxySafeDeref(); // NOLINT(misc-use-internal-linkage)

int main(int argc, char** argv) {
	if (!useTestCompositor()) return 0;
	const PrivateHome home;
	qputenv("QS_SANDBOX_RENDER_NODE", "/dev/udmabuf");
	installWlProxySafeDeref();

	const QGuiApplication app(argc, argv);
	TestDmabuf test;
	return QTest::qExec(&test, argc, argv);
}
