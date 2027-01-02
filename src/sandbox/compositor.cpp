#include "compositor.hpp"
#include <algorithm>
#include <cstdarg>
#include <cstddef>
#include <cstdint>
#include <system_error>
#include <thread>
#include <utility>

#include <fcntl.h>
#include <qcoreapplication.h>
#include <qelapsedtimer.h>
#include <qguiapplication.h>
#include <qlist.h>
#include <qlogging.h>
#include <qloggingcategory.h>
#include <qminmax.h>
#include <qnamespace.h>
#include <qobject.h>
#include <qscreen.h>
#include <qsocketnotifier.h>
#include <qstring.h>
#include <qtenvironmentvariables.h>
#include <qtmetamacros.h>
#include <qtypes.h>
#include <qwayland-server-wayland.h>
#include <sys/resource.h>
#include <unistd.h>
#include <wayland-server-core.h>
#include <wayland-server-protocol.h>
#include <wayland-util.h>
#include <wayland-version.h>

#include "../core/logcat.hpp"
#include "clipboard.hpp"
#include "layershell.hpp"
#include "seat.hpp"
#include "shm.hpp"
#include "surface.hpp"
#include "xdgshell.hpp"

#ifdef QS_SANDBOX_DMABUF
#include <qquickwindow.h>
#include <qsgrendererinterface.h>

#include "../wayland/buffer/manager.hpp"
#include "dmabuf.hpp"
#endif

namespace qs::sandbox {

namespace {
QS_LOGGING_CATEGORY(logCompositor, "quickshell.sandbox.compositor", QtWarningMsg);

void waylandLog(const char* format, va_list args) {
	if (!logCompositor().isDebugEnabled()) return;
	qCDebug(logCompositor).noquote() << QString::vasprintf(format, args).trimmed();
}
} // namespace

ClientSession* ClientSession::create(int fd, QObject* parent) {
	auto* compositor = Compositor::instance();

	auto* client = wl_client_create(compositor->display(), fd);
	if (!client) {
		::close(fd);
		return nullptr;
	}

	auto* session = new ClientSession(parent);
	session->mClient = client;
	session->destroyListener.session = session;
	session->destroyListener.listener.notify = &ClientSession::onClientDestroyed;
	wl_client_add_destroy_listener(client, &session->destroyListener.listener);
	session->resourceListener.session = session;
	session->resourceListener.listener.notify = &ClientSession::onResourceCreated;
	wl_client_add_resource_created_listener(client, &session->resourceListener.listener);
	return session;
}

void ClientSession::onResourceCreated(wl_listener* listener, void* data) {
	auto* session = reinterpret_cast<Listener*>(listener)->session; // NOLINT

	// Clients use the numbers of objects that are gone again. One that does not has libwayland keep
	// a place for each it ever used. The server's own start at the other end.
	constexpr uint32_t ofServer = 0xff000000;
	const auto number = wl_resource_get_id(static_cast<wl_resource*>(data));

	if (number < ofServer && number > limits::MAX_RESOURCES * 4) {
		session->kick("too many protocol objects");
		return;
	}

	if (++session->resourcesCreated < limits::MAX_RESOURCES) return;

	// Counting the live ones walks all of them, so it only happens once enough were made
	// to possibly be over the limit.
	auto live = 0;

	wl_client_for_each_resource(
	    session->mClient,
	    [](wl_resource* /*resource*/, void* data) {
		    (*static_cast<int*>(data))++;
		    return WL_ITERATOR_CONTINUE;
	    },
	    &live
	);

	session->resourcesCreated = live;
	if (live >= limits::MAX_RESOURCES) session->kick("too many protocol objects");
}

bool limits::filesLeft() {
	// The lowest number that is free, so all below it are taken.
	const auto next = open("/dev/null", O_RDONLY | O_CLOEXEC); // NOLINT(*-vararg)
	if (next == -1) return false;
	close(next);

	struct rlimit most = {};
	if (getrlimit(RLIMIT_NOFILE, &most) == -1) return true;
	return static_cast<rlim_t>(next) < most.rlim_cur - most.rlim_cur / 4;
}

void closeForeign(int fd) {
	try {
		std::thread([fd] { close(fd); }).detach();
	} catch (const std::system_error&) {
		// There are too many threads already.
		close(fd);
	}
}

bool ClientSession::takesBufferFd() {
	const auto held = this->mBufferFds->load();

	if (held >= limits::MAX_BUFFER_FDS) {
		this->kick("too many buffers");
		return false;
	}

	if (held >= limits::FEW_BUFFER_FDS && !limits::filesLeft()) {
		this->kick("too many buffers for the files the shell has left");
		return false;
	}

	return true;
}

void ClientSession::startWindow() {
	const auto now = Compositor::time() / 1000;
	if (now == this->commitWindow) return;
	this->commitWindow = now;
	this->commits = 0;
	this->costs = 0;
	this->mostWindows = this->windowsWithContent();
}

int ClientSession::windowsWithContent() const {
	auto count = 0;

	const auto add = [&](const auto* window, const QList<Popup*>& popups) {
		count += window->isMapped() ? 1 : 0;
		for (const auto* popup: popups) count += popup->isMapped() ? 1 : 0;
	};

	for (auto* toplevel: this->mToplevels) add(toplevel, toplevel->popups());
	for (auto* layer: this->mLayers) add(layer, layer->popupSet()->list());
	return count;
}

void ClientSession::windowMapped() {
	this->startWindow();
	this->mostWindows = std::max(this->mostWindows, this->windowsWithContent());
}

bool ClientSession::countCommit() {
	this->startWindow();
	if (++this->commits <= limits::MAX_COMMITS_PER_SECOND) return true;

	const auto windows = std::min(this->mostWindows, limits::MAX_BUSY_WINDOWS);
	if (this->commits <= windows * limits::MAX_COMMITS_PER_WINDOW) return true;
	this->kick("committing faster than frames can be shown");
	return false;
}

bool ClientSession::countCost(int commits) {
	this->startWindow();
	this->costs += commits;
	if (this->costs <= limits::MAX_COMMITS_PER_SECOND) return true;
	this->kick("committing faster than frames can be shown");
	return false;
}

ClientSession::~ClientSession() {
	if (!this->mClient) return;
	wl_list_remove(&this->destroyListener.listener.link);
	wl_list_remove(&this->resourceListener.listener.link);
	auto* client = this->mClient;
	this->mClient = nullptr;
	wl_client_destroy(client);
}

ClientSession* ClientSession::fromClient(wl_client* client) {
	auto* listener = wl_client_get_destroy_listener(client, &ClientSession::onClientDestroyed);
	if (!listener) return nullptr;
	// The wl_listener is the first member of Listener.
	return reinterpret_cast<Listener*>(listener)->session; // NOLINT
}

void ClientSession::onClientDestroyed(wl_listener* listener, void* /*data*/) {
	auto* session = reinterpret_cast<Listener*>(listener)->session; // NOLINT
	wl_list_remove(&session->destroyListener.listener.link);
	wl_list_remove(&session->resourceListener.listener.link);
	session->mClient = nullptr;
	emit session->disconnected();
}

Toplevel* ClientSession::toplevelNamed(const QString& name) const {
	for (auto* toplevel: this->mToplevels) {
		if (toplevel->title() == name && !toplevel->isFloating()) return toplevel;
	}

	return nullptr;
}

Clipboard* ClientSession::clipboard() {
	if (!this->mClipboard) this->mClipboard = new Clipboard(this);
	return this->mClipboard;
}

void ClientSession::setWindowsHidden(bool hidden) {
	if (hidden == this->mWindowsHidden) return;
	this->mWindowsHidden = hidden;

	if (hidden) {
		// Mapped or not: one that waits for its first content would come up later.
		const auto dismiss = [](const QList<Popup*>& popups) {
			for (auto* popup: popups) popup->dismiss();
		};

		for (auto* toplevel: this->mToplevels) dismiss(toplevel->popups());
		for (auto* layer: this->mLayers) dismiss(layer->popupSet()->list());
	}

	emit this->windowsHiddenChanged();
}

void ClientSession::kick(const char* reason) {
	if (!this->mClient) return;
	qCWarning(logCompositor) << "Disconnecting sandboxed client:" << reason;
	wl_client_post_implementation_error(this->mClient, "%s", reason);
	Compositor::instance()->scheduleFlush();

	// libwayland drops a client with an error when it next hears from it. One that says nothing
	// more is dropped from here, once this is no longer inside one of its requests.
	QMetaObject::invokeMethod(
	    this,
	    [this] {
		    if (this->mClient) wl_client_destroy(this->mClient);
	    },
	    Qt::QueuedConnection
	);
}

bool ClientSession::adjustBytes(qint64 delta) {
	this->bytes += delta;
	if (this->bytes <= limits::MAX_SESSION_BYTES) return true;
	this->kick("surface contents over the memory limit");
	return false;
}

bool ClientSession::adjustSurfaces(int delta) {
	this->surfaces += delta;
	if (this->surfaces <= limits::MAX_SURFACES) return true;
	this->kick("too many surfaces");
	return false;
}

bool ClientSession::adjustRegions(int delta) {
	this->regions += delta;
	if (this->regions <= limits::MAX_REGIONS) return true;
	this->kick("too many regions");
	return false;
}

void ClientSession::setLayerSurfaces(bool allowed) {
	this->mLayerSurfaces = allowed;
	if (allowed) Compositor::instance()->offerScreens();
}

bool ClientSession::addLayer(LayerSurface* layer) {
	if (this->mLayers.size() >= limits::MAX_LAYER_SURFACES) return false;
	this->mLayers.append(layer);
	return true;
}

void ClientSession::addToplevel(Toplevel* toplevel) {
	this->mToplevels.append(toplevel);
	emit this->toplevelsChanged();
}

void ClientSession::removeToplevel(Toplevel* toplevel) {
	if (this->mToplevels.removeOne(toplevel)) emit this->toplevelsChanged();
}

Compositor* Compositor::instance() {
	static auto* instance = new Compositor(); // NOLINT
	return instance;
}

Compositor::Compositor() {
	wl_log_set_handler_server(&waylandLog);

	// Made after the log handler is set.
	// NOLINTNEXTLINE(cppcoreguidelines-prefer-member-initializer)
	this->mDisplay = wl_display_create();
	if (!this->mDisplay) qFatal("Could not create the sandbox wayland display.");

#if WAYLAND_VERSION_MAJOR > 1 || WAYLAND_VERSION_MINOR >= 23
	// A worker that stops reading is disconnected instead of filling the shell's memory.
	wl_display_set_default_max_buffer_size(this->mDisplay, static_cast<size_t>(1024) * 1024);
#endif

	this->init(this->mDisplay, qMin(6, interfaceVersion()));
	wl_display_set_global_filter(this->mDisplay, &Compositor::globalVisible, this);

	this->shm = new Shm(this->mDisplay);
	this->mOutput = new Output(this->mDisplay);
	this->mSeat = new Seat(this);
	this->dataDevices = new DataDeviceManager(this->mDisplay);
	this->xdgWmBase = new XdgWmBase(this->mDisplay);
	this->viewporter = new Viewporter(this->mDisplay);
	this->fractionalScale = new FractionalScaleManager(this->mDisplay);

	auto* loop = wl_display_get_event_loop(this->mDisplay);

	this->notifier = new QSocketNotifier(wl_event_loop_get_fd(loop), QSocketNotifier::Read, this);

	QObject::connect(this->notifier, &QSocketNotifier::activated, this, &Compositor::onReadable);

	QObject::connect(qApp, &QCoreApplication::aboutToQuit, this, [this] {
		wl_display_destroy_clients(this->mDisplay);
	});
}

Compositor::~Compositor() {
	wl_display_destroy_clients(this->mDisplay);
	wl_display_destroy(this->mDisplay);
}

uint32_t Compositor::time() {
	static const auto timer = [] {
		QElapsedTimer timer;
		timer.start();
		return timer;
	}();

	return static_cast<uint32_t>(timer.elapsed());
}

void Compositor::onReadable() {
	auto* loop = wl_display_get_event_loop(this->mDisplay);
	wl_event_loop_dispatch(loop, 0);
	wl_display_flush_clients(this->mDisplay);
}

void Compositor::offerScreens() {
	if (this->layerShell) return;
	this->layerShell = new LayerShell(this->mDisplay);

	const auto add = [this](QScreen* screen) {
		auto* output = new Output(this->mDisplay, screen);
		this->screenOutputs.append(output);
		QObject::connect(screen, &QScreen::geometryChanged, this, [output] { output->sendChanged(); });
	};

	for (auto* screen: QGuiApplication::screens()) add(screen);

	QObject::connect(qGuiApp, &QGuiApplication::screenAdded, this, [this, add](QScreen* screen) {
		add(screen);
		this->scheduleFlush();
	});

	QObject::connect(qGuiApp, &QGuiApplication::screenRemoved, this, [this](QScreen* screen) {
		for (auto* output: std::as_const(this->screenOutputs)) {
			if (output->screen() != screen) continue;
			// The screen may still say it changed on its way out.
			QObject::disconnect(screen, &QScreen::geometryChanged, this, nullptr);
			this->screenOutputs.removeOne(output);
			// What workers hold of it stays theirs to release, and names no screen from here on.
			delete output;
			break;
		}

		this->scheduleFlush();
	});
}

Output* Compositor::outputFor(const ClientSession* session, QScreen* screen) const {
	if (!session || !session->layerSurfaces()) return this->mOutput;
	if (!screen) screen = QGuiApplication::primaryScreen();

	for (auto* output: this->screenOutputs) {
		if (output->screen() == screen) return output;
	}

	return this->screenOutputs.isEmpty() ? nullptr : this->screenOutputs.first();
}

Output* Compositor::knownOutput(quint64 number) const {
	if (number == this->mOutput->number()) return this->mOutput;

	for (auto* known: this->screenOutputs) {
		if (known->number() == number) return known;
	}

	return nullptr;
}

// What a worker was not given it does not get to speak of either: linux-dmabuf without the
// GPU, the layer shell and the real screens without leave to put windows on them.
bool Compositor::globalVisible(const wl_client* client, const wl_global* global, void* data) {
	auto* self = static_cast<Compositor*>(data);
	// NOLINTNEXTLINE(cppcoreguidelines-pro-type-const-cast)
	auto* session = ClientSession::fromClient(const_cast<wl_client*>(client));
	const auto* interface = wl_global_get_interface(global);

#ifdef QS_SANDBOX_DMABUF
	if (interface == LinuxDmabuf::interface()) return session && session->gpu();
#endif

	const auto layers = session && session->layerSurfaces();
	if (interface == LayerShell::interface()) return layers;

	if (interface == QtWaylandServer::wl_output::interface()) {
		const auto* output = static_cast<QtWaylandServer::wl_output*>(wl_global_get_user_data(global));
		return (output == self->mOutput) != layers;
	}

	return true;
}

// Static only in a build without dmabuf support.
// NOLINTNEXTLINE(readability-convert-member-functions-to-static)
QString Compositor::gpuRenderNode() {
#ifdef QS_SANDBOX_DMABUF
	using qs::wayland::buffer::WlBufferManager;

	// The buffer manager speaks to the host's compositor, which only a wayland host has.
	if (QGuiApplication::platformName() != "wayland") return {};

	// For trying the GPU path where the shell's own renderer is software and names no device.
	static const auto assumedNode = qEnvironmentVariable("QS_SANDBOX_RENDER_NODE");

	if (!this->dmabufTried && !assumedNode.isEmpty()) {
		this->dmabufTried = true;
		this->dmabuf = LinuxDmabuf::create(this->mDisplay, assumedNode);
	}

	if (!this->dmabufTried) {
		auto* manager = WlBufferManager::instance();

		if (!manager->isReady()) {
			// With OpenGL the formats can be asked of the platform's display. Otherwise they
			// come from a window that has its scene graph.
			if (QQuickWindow::graphicsApi() == QSGRendererInterface::OpenGL) {
				(void) manager->initWithoutWindow();
			} else {
				for (auto* window: QGuiApplication::allWindows()) {
					auto* quickWindow = qobject_cast<QQuickWindow*>(window);
					if (!quickWindow || !quickWindow->isSceneGraphInitialized()) continue;
					manager->initWindow(quickWindow);
					break;
				}
			}
		}

		// Not known yet: a later worker asks again.
		if (manager->importFormats().isEmpty() && manager->renderNode().isEmpty()) return {};

		this->dmabufTried = true;
		this->dmabuf = LinuxDmabuf::create(this->mDisplay);
	}

	return this->dmabuf ? this->dmabuf->renderNode() : QString();
#else
	return {};
#endif
}

void Compositor::scheduleFlush() {
	if (this->flushScheduled) return;
	this->flushScheduled = true;
	QMetaObject::invokeMethod(this, &Compositor::flush, Qt::QueuedConnection);
}

void Compositor::flush() {
	this->flushScheduled = false;
	wl_display_flush_clients(this->mDisplay);
}

void Compositor::compositor_create_surface(Resource* resource, uint32_t id) {
	auto* session = ClientSession::fromClient(resource->client());

	if (!session || !session->adjustSurfaces(1)) {
		if (session) session->adjustSurfaces(-1);
		return;
	}

	new Surface(session, resource->client(), id, resource->version());
}

void Compositor::compositor_create_region(Resource* resource, uint32_t id) {
	auto* session = ClientSession::fromClient(resource->client());

	if (!session || !session->adjustRegions(1)) {
		if (session) session->adjustRegions(-1);
		return;
	}

	new Region(session, resource->client(), id, resource->version());
}

} // namespace qs::sandbox
