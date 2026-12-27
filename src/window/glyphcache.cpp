#include "glyphcache.hpp"

#include <private/qquickrendercontrol_p.h>
#include <private/qsgadaptationlayer_p.h>
#include <private/qsgareaallocator_p.h>
#include <private/qsgcontext_p.h>
#include <private/qsgdefaultcontext_p.h>
#include <private/qsgdefaultrendercontext_p.h>
#include <private/qsgrhidistancefieldglyphcache_p.h>
#include <qcoreapplication.h>
#include <qrawfont.h>
#include <qsize.h>

namespace qs::window {

namespace {

using GlyphCache = QSGRhiDistanceFieldGlyphCache;

constexpr int ATLAS_WIDTH = 8192;

void useSingleAtlas(GlyphCache& cache);

// Only an explicit instantiation may name a private member.
template <auto Allocator>
struct AllocatorAccess {
	friend void useSingleAtlas(GlyphCache& cache) {
		if (cache.*Allocator) return;
		const auto limit = cache.maxTextureSize();
		if (limit < ATLAS_WIDTH) return;
		cache.*Allocator = new QSGAreaAllocator(QSize(ATLAS_WIDTH, limit));
	}
};

template struct AllocatorAccess<&GlyphCache::m_areaAllocator>;

// QSGAreaAllocator scatters glyphs over a wide or square area, and the texture spans them all.
// A second texture is no way out, Qt frees the wrong slots in it; see requestGlyphs().
class RenderContext: public QSGDefaultRenderContext {
public:
	using QSGDefaultRenderContext::QSGDefaultRenderContext;

	QSGDistanceFieldGlyphCache* distanceFieldGlyphCache(const QRawFont& font, int quality) override {
		auto* cache = this->QSGDefaultRenderContext::distanceFieldGlyphCache(font, quality);
		// NOLINTNEXTLINE(cppcoreguidelines-pro-type-static-cast-downcast)
		if (cache) useSingleAtlas(static_cast<GlyphCache&>(*cache));
		return cache;
	}
};

class Context: public QSGDefaultContext {
public:
	QSGRenderContext* createRenderContext() override { return new RenderContext(this); }
};

} // namespace

void installGlyphCache() {
	if (QQuickRenderControlPrivate::sg) return;
	qAddPostRoutine(QQuickRenderControlPrivate::cleanup);
	QQuickRenderControlPrivate::sg = new Context();
}

} // namespace qs::window
