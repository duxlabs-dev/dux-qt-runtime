#pragma once

#include <atomic>
#include <cstdint>
#include <memory>

#include <qlist.h>
#include <qobject.h>
#include <qscreen.h>
#include <qsocketnotifier.h>
#include <qstring.h>
#include <qtclasshelpermacros.h>
#include <qtmetamacros.h>
#include <qtypes.h>
#include <qwayland-server-wayland.h>
#include <wayland-server-core.h>

namespace qs::sandbox {

class Surface;  // NOLINT(cppcoreguidelines-virtual-class-destructor)
class Toplevel; // NOLINT(cppcoreguidelines-virtual-class-destructor)
class Seat;
class Output;
class XdgWmBase;
class Viewporter;
class Shm;
class FractionalScaleManager;
class LinuxDmabuf;
class LayerShell;
class LayerSurface; // NOLINT(cppcoreguidelines-virtual-class-destructor)
class Clipboard;
class DataDeviceManager;

// Limits on what one worker may make the shell hold. A worker over one is disconnected.
namespace limits {
constexpr int MAX_SURFACES = 64;
constexpr int MAX_REGIONS = 256;
// A round window on a large screen has a few for each row of its corners.
constexpr int MAX_REGION_RECTS = 2048;
// Of changed contents. With more, all of it is copied.
constexpr int MAX_DAMAGE_RECTS = 256;
constexpr int MAX_FRAME_CALLBACKS = 32;
constexpr int MAX_BUFFER_AXIS = 8192;
// A window that fills a screen of 7680x4320 fits.
constexpr qint64 MAX_BUFFER_PIXELS = 32LL * 1024 * 1024;
// Copies of surface contents the shell holds for one worker.
constexpr qint64 MAX_SESSION_BYTES = 384LL * 1024 * 1024;
constexpr int MAX_TITLE_LENGTH = 256;
// Popups open on one window at a time.
constexpr int MAX_POPUPS = 8;
// A popup is a menu or a hint next to what it is for, not a screen of its own.
constexpr int MAX_POPUP_AXIS = 1024;
constexpr int MAX_POPUP_OFFSET = 512;
// Files of buffers the shell holds open for one worker: one for each pool of memory, and at
// most two for each plane of a GPU buffer.
constexpr int MAX_BUFFER_FDS = MAX_SURFACES * 3;
// A worker with this few is not the one to disconnect when the shell runs out of them.
constexpr int FEW_BUFFER_FDS = 32;
// Windows of its own a worker has on the screens at a time, if it may have any.
constexpr int MAX_LAYER_SURFACES = 8;
constexpr int MAX_NAMESPACE_LENGTH = 64;
// Protocol objects of any kind. Each costs the shell memory, and most kinds have no other cap.
constexpr int MAX_RESOURCES = 4096;
// A worker past it is not waiting for its frames to be shown.
constexpr int MAX_COMMITS_PER_SECOND = 1000;
// For each window that shows something, up to so many. Above any refresh rate.
constexpr int MAX_COMMITS_PER_WINDOW = 300;
constexpr int MAX_BUSY_WINDOWS = 16;
// What costs the shell more than a commit is counted by itself, up to MAX_COMMITS_PER_SECOND. A
// popup or a window of the worker's own: the shell opens a window of its own for each.
constexpr int COMMITS_PER_WINDOW = 25;
// Contents the shell copies when it has shown nothing since the last it copied, or never copied
// any.
constexpr qint64 COPIED_BYTES_PER_COMMIT = 512LL * 1024;
// The same for rows, as each can be a read of its own however short it is.
constexpr int COPIED_ROWS_PER_COMMIT = 256;

// If the shell can open files for a worker and still have a quarter of what it may open for
// itself. All workers draw on that one number, whatever each may have.
[[nodiscard]] bool filesLeft();
} // namespace limits

// Closes a file of a worker's that is not what it should be. That can wait, as for a disk on the
// network, so it is not this thread that does it.
void closeForeign(int fd);

// One connected worker.
class ClientSession: public QObject {
	Q_OBJECT;

public:
	~ClientSession() override;
	Q_DISABLE_COPY_MOVE(ClientSession);

	// Takes ownership of fd. Returns null if the client could not be created.
	static ClientSession* create(int fd, QObject* parent);
	static ClientSession* fromClient(wl_client* client);

	[[nodiscard]] wl_client* client() const { return this->mClient; }
	[[nodiscard]] const QList<Toplevel*>& toplevels() const { return this->mToplevels; }
	[[nodiscard]] Toplevel* toplevelNamed(const QString& name) const;

	// If the worker may hand over buffers it rendered on the GPU.
	[[nodiscard]] bool gpu() const { return this->mGpu; }
	void setGpu(bool gpu) { this->mGpu = gpu; }

	[[nodiscard]] qreal defaultScale() const { return this->mDefaultScale; }
	void setDefaultScale(qreal scale) { this->mDefaultScale = scale; }

	// If the worker may put windows of its own on the screens. To be set before the worker
	// first looks at what the compositor offers.
	[[nodiscard]] bool layerSurfaces() const { return this->mLayerSurfaces; }
	void setLayerSurfaces(bool allowed);
	// If the shell shows nothing of the worker's own windows and popups for now.
	[[nodiscard]] bool windowsHidden() const { return this->mWindowsHidden; }
	void setWindowsHidden(bool hidden);
	[[nodiscard]] const QList<LayerSurface*>& layers() const { return this->mLayers; }
	// False if the worker has as many as it may.
	bool addLayer(LayerSurface* layer);
	void removeLayer(LayerSurface* layer) { this->mLayers.removeOne(layer); }
	// A layer surface made its first commit and waits to be told its size.
	void announceLayer(LayerSurface* layer) {
		if (this->countCost(limits::COMMITS_PER_WINDOW)) emit this->layerSurfaceReady(layer);
	}

	[[nodiscard]] Clipboard* clipboard();

	// Disconnects the worker for breaking a limit or the protocol.
	void kick(const char* reason);
	// The count of buffer files the shell holds open for this worker.
	// If it may have the shell hold one more. Disconnects it if not.
	[[nodiscard]] bool takesBufferFd();
	[[nodiscard]] const std::shared_ptr<std::atomic<int>>& bufferFds() const {
		return this->mBufferFds;
	}
	// False, after kicking the worker, if it holds too much.
	bool adjustBytes(qint64 delta);
	bool adjustSurfaces(int delta);
	bool adjustRegions(int delta);
	bool countCommit();
	// A window has content now, and may draw more for the rest of the second.
	void windowMapped();
	// Counts what costs the shell as much as that many commits.
	bool countCost(int commits);

	void addToplevel(Toplevel* toplevel);
	void removeToplevel(Toplevel* toplevel);
	void toplevelRenamed() { emit this->toplevelsChanged(); }

signals:
	// A toplevel appeared, went away or changed its title.
	void toplevelsChanged();
	// The connection is gone, whichever side ended it.
	void disconnected();
	// A window of the worker's own waits to be shown.
	void layerSurfaceReady(qs::sandbox::LayerSurface* layer);
	// The shell made a window of its own for a popup of the worker's.
	void popupWindowMade(QObject* window);
	void windowsHiddenChanged();
	// The user had the worker copy this.
	void textCopied(const QString& text);

private:
	explicit ClientSession(QObject* parent): QObject(parent) {}
	static void onClientDestroyed(wl_listener* listener, void* data);
	static void onResourceCreated(wl_listener* listener, void* data);

	struct Listener {
		wl_listener listener = {};
		ClientSession* session = nullptr;
	};

	Listener destroyListener;
	Listener resourceListener;
	// Created since the live ones were last counted.
	int resourcesCreated = 0;
	// Shared with the buffers themselves, which the renderer may let go of on its own thread
	// and after the worker is gone.
	std::shared_ptr<std::atomic<int>> mBufferFds = std::make_shared<std::atomic<int>>(0);
	[[nodiscard]] int windowsWithContent() const;
	// The most there were in this second. One that was closed has drawn too.
	int mostWindows = 0;
	void startWindow();

	int commits = 0;
	int costs = 0;
	uint32_t commitWindow = 0;
	wl_client* mClient = nullptr;
	Clipboard* mClipboard = nullptr;
	QList<Toplevel*> mToplevels;
	QList<LayerSurface*> mLayers;
	qreal mDefaultScale = 1.0;
	bool mGpu = false;
	bool mLayerSurfaces = false;
	bool mWindowsHidden = false;
	qint64 bytes = 0;
	int surfaces = 0;
	int regions = 0;
};

// The private Wayland server workers connect to. It has no listening socket: each worker gets
// one end of a socket pair, so nothing else can connect.
// NOLINTNEXTLINE(misc-multiple-inheritance)
class Compositor
    : public QObject
    , public QtWaylandServer::wl_compositor {
	Q_OBJECT;

public:
	~Compositor() override;
	Q_DISABLE_COPY_MOVE(Compositor);

	static Compositor* instance();

	[[nodiscard]] wl_display* display() const { return this->mDisplay; }
	[[nodiscard]] Seat* seat() const { return this->mSeat; }
	[[nodiscard]] Output* output() const { return this->mOutput; }
	// The output a surface of that worker is on when the shell shows it on that screen.
	[[nodiscard]] Output* outputFor(const ClientSession* session, QScreen* screen) const;
	// Null if its screen is gone.
	[[nodiscard]] Output* knownOutput(quint64 number) const;
	// Makes the layer shell and an output for each screen, for the workers that may use them.
	void offerScreens();
	// Path of the render node workers can render on, once the shell's renderer is known to
	// sample their buffers. Empty if it cannot, and in a build without dmabuf support.
	[[nodiscard]] QString gpuRenderNode();
	[[nodiscard]] uint32_t nextSerial() const { return wl_display_next_serial(this->mDisplay); }
	// Milliseconds on the clock input and frame events are stamped with.
	[[nodiscard]] static uint32_t time();

	// Sends what was queued for the workers. Anything that sends an event outside of a
	// dispatch of their requests has to ask for this.
	void scheduleFlush();

protected:
	void compositor_create_surface(Resource* resource, uint32_t id) override;
	void compositor_create_region(Resource* resource, uint32_t id) override;

private slots:
	void onReadable();
	void flush();

private:
	explicit Compositor();
	static bool globalVisible(const wl_client* client, const wl_global* global, void* data);

	bool flushScheduled = false;
	bool dmabufTried = false;
	LinuxDmabuf* dmabuf = nullptr;

	wl_display* mDisplay = nullptr;
	QSocketNotifier* notifier = nullptr;
	Shm* shm = nullptr;
	Seat* mSeat = nullptr;
	Output* mOutput = nullptr;
	// One for each screen of the shell, once a worker may use them.
	QList<Output*> screenOutputs;
	LayerShell* layerShell = nullptr;
	XdgWmBase* xdgWmBase = nullptr;
	DataDeviceManager* dataDevices = nullptr;
	Viewporter* viewporter = nullptr;
	FractionalScaleManager* fractionalScale = nullptr;
};

} // namespace qs::sandbox
