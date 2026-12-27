#include "renderthread.hpp"
#include <algorithm>
#include <chrono>
#include <functional>
#include <memory>
#include <utility>

#include <private/qfont_p.h>
#include <private/qquickanimatorcontroller_p.h>
#include <private/qquickrendercontrol_p.h>
#include <private/qquickwindow_p.h>
#include <private/qsgdefaultrendercontext_p.h>
#include <private/qvulkandefaultinstance_p.h>
#include <qabstractanimation.h>
#include <qcontainerfwd.h>
#include <qcoreapplication.h>
#include <qcoreevent.h>
#include <qlist.h>
#include <qnamespace.h>
#include <qobject.h>
#include <qobjectdefs.h>
#include <qopenglcontext.h>
#include <qquickgraphicsconfiguration.h>
#include <qquickwindow.h>
#include <qsgrendererinterface.h>
#include <qsize.h>
#include <qstring.h>
#include <qsurfaceformat.h>
#include <qtenvironmentvariables.h>
#include <qthread.h>
#include <qthreadpool.h>
#include <qtimer.h>
#include <qtversionchecks.h>
#include <qtypes.h>
#include <qvulkaninstance.h>
#include <rhi/qrhi.h>
#include <rhi/qrhi_platform.h>

#ifdef __GLIBC__
#include <malloc.h>
#endif

#if QT_VERSION < QT_VERSION_CHECK(6, 10, 0)
#include <private/qfontengine_p.h>
#include <private/qsgcontext_p.h>
#include <qhash.h>
#endif

namespace qs::wayland::render {

namespace {

QRhi* createGlesDevice(const QSurfaceFormat& format, QOffscreenSurface* surface) {
	QRhiGles2InitParams params;
	params.format = format;
	params.fallbackSurface = surface;
	return QRhi::create(QRhi::OpenGLES2, &params);
}

QRhi* createVulkanDevice(QVulkanInstance* instance, const QByteArrayList& extensions) {
	if (!instance) return nullptr;

	QRhiVulkanInitParams params;
	params.inst = instance;
	params.deviceExtensions = extensions;
	return QRhi::create(QRhi::Vulkan, &params);
}

// Leaked so no static destructor ends a thread; acquire() empties it as the application quits.
QList<std::shared_ptr<RenderThread>>& idleThreads() {
	static auto* threads = new QList<std::shared_ptr<RenderThread>>(); // NOLINT
	return *threads;
}

QList<std::weak_ptr<RenderThread>>& drawingThreads() {
	static auto* threads = new QList<std::weak_ptr<RenderThread>>(); // NOLINT
	return *threads;
}

// A device per window costs a context, its driver threads and its programs for every surface.
bool sharingEnabled() {
	static const bool enabled = qEnvironmentVariable("QS_RENDER_SHARE") != "0";
	return enabled;
}

constexpr qsizetype MAX_IDLE_THREADS = 1;
// Past the half second Mesa keeps a freed buffer; see pb_cache_init() callers.
constexpr auto SWEEP_DELAY = std::chrono::seconds(2);
constexpr int SWEEP_EDGE = 64;
// Windows destroyed while the application quits end their threads.
bool IDLE_CLOSED = false; // NOLINT
// Net engines the thread's font cache may gain over its size after the last flush.
constexpr qsizetype FONT_GROWTH = 16;
// QFontCache's fast_timeout.
constexpr auto FONT_TRIM_DELAY = std::chrono::seconds(10);
// Lets the other windows flushing in the same batch sync first.
constexpr auto FONT_PRUNE_DELAY = std::chrono::milliseconds(100);
constexpr int FONT_PRUNE_PASSES = 8;

qsizetype fontEngines() { return QFontCache::instance()->engineCacheCount.size(); }

#if QT_VERSION < QT_VERSION_CHECK(6, 10, 0)
struct FontEngineAccess: QSGRenderContext {
	static QHash<QFontEngine*, int>& engines(QSGRenderContext* context) {
		return context->*&FontEngineAccess::m_fontEnginesToClean;
	}
};
#endif

void flushGlyphCaches(QSGDefaultRenderContext* context) {
#if QT_VERSION >= QT_VERSION_CHECK(6, 10, 0)
	context->flushGlyphCaches();
#else
	// invalidateGlyphCaches() releases these too, but also deletes curve glyph atlases still in use.
	auto& engines = FontEngineAccess::engines(context);
	for (auto it = engines.begin(); it != engines.end();) {
		if (it.value() != 0) {
			++it;
			continue;
		}
		it.key()->clearGlyphCache(context);
		if (!it.key()->ref.deref()) delete it.key();
		it = engines.erase(it);
	}
#endif
}

// Off the main thread QFontCache never trims itself, and on it its timer slows to minutes while
// pinned engines keep it from shrinking; see QFontCache::increaseCost() and decreaseCache().
bool pruneFonts(int passes) {
	auto* cache = QFontCache::instance();
	const auto cached = cache->engineCacheCount.size();
	auto size = cached;

	for (auto pass = 0; pass < passes; ++pass) {
		// QFontCache::timerEvent() runs decreaseCache() whatever the timer id.
		auto event = QTimerEvent(Qt::TimerId::Invalid);
		cache->event(&event);
		const auto pruned = cache->engineCacheCount.size();
		if (pruned == size) break;
		size = pruned;
	}

	return size < cached;
}

// newFallbackSurface() creates a context to resolve the format, so resolve each one once.
QOffscreenSurface* createFallbackSurface(const QSurfaceFormat& format) {
	static auto* resolved = new QList<std::pair<QSurfaceFormat, QSurfaceFormat>>(); // NOLINT
	const auto requested = [&format](const auto& entry) { return entry.first == format; };
	const auto found = std::ranges::find_if(*resolved, requested);

	if (found == resolved->end()) {
		auto* surface = QRhiGles2InitParams::newFallbackSurface(format);
		resolved->append({format, surface->format()});
		return surface;
	}

	auto* surface = new QOffscreenSurface();
	surface->setFormat(found->second);
	surface->create();
	return surface;
}

} // namespace

void RenderThread::prepareWindow(QQuickWindow* window) {
	if (QQuickWindow::graphicsApi() != QSGRendererInterface::Vulkan) return;
	// A window with a render control gets no instance; see QSGRhiSupport::prepareWindowForRhi().
	if (!window->vulkanInstance()) window->setVulkanInstance(QVulkanDefaultInstance::instance());
}

std::shared_ptr<RenderThread> RenderThread::acquire(QQuickWindow* window) {
	static auto connected = false;
	if (!std::exchange(connected, true)) {
		auto* app = QCoreApplication::instance();
		QObject::connect(app, &QCoreApplication::aboutToQuit, app, [] {
			IDLE_CLOSED = true;
			idleThreads().clear();
		});
	}

	const auto format = window->requestedFormat();
	auto& drawing = drawingThreads();
	drawing.removeIf([](const std::weak_ptr<RenderThread>& thread) { return thread.expired(); });

	if (sharingEnabled()) {
		for (const auto& candidate: drawing) {
			const auto thread = candidate.lock();
			if (thread->format != format || thread->screen != window->screen()) continue;
			if (!thread->device || thread->deviceLost()) continue;
			RenderThread::prepareWindow(window);
			return thread;
		}
	}

	auto& idle = idleThreads();
	const auto suits = [&format](const std::shared_ptr<RenderThread>& thread) {
		return thread->format == format;
	};
	const auto found = std::ranges::find_if(idle, suits);
	auto thread = found == idle.end() ? std::make_shared<RenderThread>(window) : *found;
	if (found != idle.end()) {
		idle.erase(found);
		RenderThread::prepareWindow(window);
	}

	thread->screen = window->screen();
	drawing.append(thread);
	return thread;
}

void RenderThread::checkGraphicsReset() {
	if (!this->device || this->device->backend() != QRhi::OpenGLES2) return;
	// NOLINTNEXTLINE(cppcoreguidelines-pro-type-static-cast-downcast)
	const auto* handles = static_cast<const QRhiGles2NativeHandles*>(this->device->nativeHandles());
	auto* context = handles->context;
	auto* surface = context->surface();
	if (!surface || context->makeCurrent(surface) || context->isValid()) return;
	this->graphicsReset = true;
}

bool RenderThread::deviceLost() const {
	return this->graphicsReset || (this->device && this->device->isDeviceLost());
}

void RenderThread::recycle(std::shared_ptr<RenderThread> thread) {
	if (IDLE_CLOSED) return;
	thread->sweepLater();
	if (thread.use_count() > 1) return;

	drawingThreads().removeIf([&thread](const std::weak_ptr<RenderThread>& drawing) {
		return drawing.lock() == thread;
	});
	auto& idle = idleThreads();
	if (idle.size() >= MAX_IDLE_THREADS) idle.removeFirst();
	idle.append(std::move(thread));
}

void RenderThread::attach(QQuickWindow* window) { this->windows.append(window); }

void RenderThread::detach(QQuickWindow* window) {
	this->windows.removeOne(window);
	this->fontFlushes.remove(window);
	if (this->windows.isEmpty()) this->fontTimer->stop();
}

// Animator types run on the render thread; see QSGRenderThread::syncAndRender().
void RenderThread::advanceAnimators() {
	if (!this->animators || !this->animators->isRunning()) return;

	for (auto* window: this->windows) QQuickWindowPrivate::get(window)->animationController->lock();
	this->animators->advance();
	for (auto* window: this->windows) QQuickWindowPrivate::get(window)->animationController->unlock();
}

void RenderThread::sweepLater() { this->sweepTimer.start(); }

// A text material pins its font engine in the render context until flushGlyphCaches(), which Qt
// only calls after a font change and only while the GUI thread is blocked, as other threads touch
// the engines' glyph caches; see QSGTextMaskMaterial::updateCache().
bool RenderThread::syncFonts(QQuickWindow* window) {
	auto* context = qobject_cast<QSGDefaultRenderContext*>(QQuickWindowPrivate::get(window)->context);
	if (!context) return false;

	if (!this->fontFlushes.remove(window)) {
		if (!this->fontTimer->isActive() && this->fontsGrown()) this->fontTimer->start();
		return false;
	}

	flushGlyphCaches(context);
	return true;
}

void RenderThread::releaseFonts(QQuickWindow* window) {
	auto* context = qobject_cast<QSGDefaultRenderContext*>(QQuickWindowPrivate::get(window)->context);
	// Pending glyph uploads hold textures of resized caches until the next frame commits them.
	if (context && !context->maybeGlyphCacheResourceUpdates()) context->resetGlyphCacheResources();
	this->pruneTimer->start();
}

// The cache also shrinks without a flush, from sweep() or Qt's own trims of a shared cache.
bool RenderThread::fontsGrown() {
	const auto engines = fontEngines();
	this->fontsSettled = std::min(this->fontsSettled, engines);
	return engines > this->fontsSettled + FONT_GROWTH;
}

void RenderThread::flushFontsSoon() {
	this->fontTimer->stop();
	if (!this->fontsGrown()) return;

	for (auto* window: std::as_const(this->windows)) {
		if (this->fontFlushes.contains(window)) continue;
		this->fontFlushes.insert(window);
		// An idle window would keep its engines until it next draws.
		QMetaObject::invokeMethod(
		    window,
		    [window] {
			    if (!window->isExposed()) return;
			    auto* control = QQuickWindowPrivate::get(window)->renderControl;
			    if (control) QQuickRenderControlPrivate::get(control)->maybeUpdate();
		    },
		    Qt::QueuedConnection
		);
	}
}

// QRhiGles2 frees released GL objects in beginOffscreenFrame(), QRhiVulkan only those of
// one frame slot there and the rest in finish(); see executeDeferredReleases().
void RenderThread::freeReleased() {
	if (!this->device) return;

	if (this->device->backend() == QRhi::Vulkan) {
		this->device->finish();
		return;
	}

	QRhiCommandBuffer* commands = nullptr;
	if (this->device->beginOffscreenFrame(&commands) != QRhi::FrameOpSuccess) return;

	// GL keeps the attachments of the target drawn last until another target is drawn.
	if (this->parking) {
		commands->beginPass(this->parking.get(), Qt::transparent, {1.0F, 0});
		commands->endPass();
	}

	this->device->endOffscreenFrame();
}

// Mesa caches a freed buffer and drops it only when a later free finds it expired; see
// pb_cache_add_buffer().
void RenderThread::sweep() {
	const auto pruned = pruneFonts(FONT_PRUNE_PASSES);
	if (std::exchange(this->fontsPruned, false) || pruned) {
#ifdef __GLIBC__
		QThreadPool::globalInstance()->start([] { malloc_trim(0); });
#endif
	}

	if (!this->device) return;

	const auto size = QSize(SWEEP_EDGE, SWEEP_EDGE);
	auto texture = std::unique_ptr<QRhiTexture>(this->device->newTexture(QRhiTexture::RGBA8, size));
	if (!texture->create()) return;

	texture.reset();
	this->freeReleased();
}

RenderThread::RenderThread(QQuickWindow* window)
    : format(window->requestedFormat())
    , threaded(qEnvironmentVariable("QS_RENDER_THREAD") != "0") {
	const auto vulkan = QQuickWindow::graphicsApi() == QSGRendererInterface::Vulkan;
	RenderThread::prepareWindow(window);

	if (!vulkan) this->surface.reset(createFallbackSurface(this->format));
	auto* instance = window->vulkanInstance();
	const auto extensions = window->graphicsConfiguration().deviceExtensions();

	this->sweepTimer.setSingleShot(true);
	this->sweepTimer.setInterval(SWEEP_DELAY);
	QObject::connect(&this->sweepTimer, &QTimer::timeout, &this->sweepTimer, [this] {
		this->submit([this] { this->sweep(); });
	});

	if (this->threaded) {
		this->renderThread.setObjectName(QStringLiteral("qs-render"));
		this->worker.moveToThread(&this->renderThread);
		this->renderThread.start();
	}
	this->invoke([this, vulkan, instance, extensions] {
		if (vulkan) this->device.reset(createVulkanDevice(instance, extensions));
		else this->device.reset(createGlesDevice(this->format, this->surface.get()));
		if (!vulkan && this->device) this->createParking();

		this->fontTimer = std::make_unique<QTimer>();
		this->fontTimer->setSingleShot(true);
		this->fontTimer->setInterval(FONT_TRIM_DELAY);
		auto* fontTimer = this->fontTimer.get();
		QObject::connect(fontTimer, &QTimer::timeout, fontTimer, [this] { this->flushFontsSoon(); });

		this->pruneTimer = std::make_unique<QTimer>();
		this->pruneTimer->setSingleShot(true);
		this->pruneTimer->setInterval(FONT_PRUNE_DELAY);
		auto* pruneTimer = this->pruneTimer.get();
		QObject::connect(pruneTimer, &QTimer::timeout, pruneTimer, [this] {
			this->fontsPruned |= pruneFonts(1);
			this->fontsSettled = fontEngines();
		});

		// Qt's default driver steps this thread's animators on a 16 ms timer, not per frame.
		if (!this->threaded) return;
		this->animators = std::make_unique<QAnimationDriver>();
		this->animators->install();
	});
}

void RenderThread::createParking() {
	const auto flags = QRhiTexture::RenderTarget;
	this->parkingTexture.reset(this->device->newTexture(QRhiTexture::RGBA8, QSize(1, 1), 1, flags));
	if (!this->parkingTexture->create()) return;

	auto target = std::unique_ptr<QRhiTextureRenderTarget>(
	    this->device->newTextureRenderTarget({QRhiColorAttachment(this->parkingTexture.get())})
	);
	this->parkingPass.reset(target->newCompatibleRenderPassDescriptor());
	target->setRenderPassDescriptor(this->parkingPass.get());
	if (target->create()) this->parking = std::move(target);
}

RenderThread::~RenderThread() {
	this->invoke([this] {
		this->pruneTimer.reset();
		this->fontTimer.reset();
		this->animators.reset();
		this->parking.reset();
		this->parkingPass.reset();
		this->parkingTexture.reset();
		this->device.reset();
		this->worker.moveToThread(QCoreApplication::instance()->thread());
	});
	if (!this->threaded) return;
	this->renderThread.quit();
	this->renderThread.wait();
}

void RenderThread::invoke(const std::function<void()>& work) {
	if (QThread::currentThread() == this->worker.thread()) {
		work();
		return;
	}
	QMetaObject::invokeMethod(&this->worker, work, Qt::BlockingQueuedConnection);
}

} // namespace qs::wayland::render
