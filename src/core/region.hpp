#pragma once

#include <qobject.h>
#include <qqmlengine.h>
#include <qqmlintegration.h>
#include <qqmllist.h>
#include <qquickitem.h>
#include <qregion.h>
#include <qtmetamacros.h>
#include <qtypes.h>

///! Shape of a Region.
/// See @@Region.shape.
namespace RegionShape { // NOLINT
Q_NAMESPACE;
QML_ELEMENT;

enum Enum : quint8 {
	Rect = 0,
	Ellipse = 1,
};
Q_ENUM_NS(Enum);

} // namespace RegionShape

///! Intersection strategy for Regions.
/// See @@Region.intersection.
namespace Intersection { // NOLINT
Q_NAMESPACE;
QML_ELEMENT;

enum Enum : quint8 {
	/// Combine this region, leaving a union of this and the other region. (opposite of `Subtract`)
	Combine = 0,
	/// Subtract this region, cutting this region out of the other. (opposite of `Combine`)
	Subtract = 1,
	/// Create an intersection of this region and the other, leaving only
	/// the area covered by both. (opposite of `Xor`)
	Intersect = 2,
	/// Create an intersection of this region and the other, leaving only
	/// the area not covered by both. (opposite of `Intersect`)
	Xor = 3,
};
Q_ENUM_NS(Enum);

} // namespace Intersection

///! A composable region used as a mask.
/// See @@QsWindow.mask.
class PendingRegion: public QObject {
	Q_OBJECT;
	/// Defaults to `Rect`.
	Q_PROPERTY(RegionShape::Enum shape MEMBER mShape NOTIFY shapeChanged);
	/// The way this region interacts with its parent region. Defaults to `Combine`.
	Q_PROPERTY(Intersection::Enum intersection MEMBER mIntersection NOTIFY intersectionChanged);

	/// The item that determines the geometry of the region.
	/// `item` overrides @@x, @@y, @@width and @@height.
	Q_PROPERTY(QQuickItem* item MEMBER mItem WRITE setItem NOTIFY itemChanged);

	/// Defaults to 0. Does nothing if @@item is set.
	Q_PROPERTY(qint32 x MEMBER mX NOTIFY xChanged);
	/// Defaults to 0. Does nothing if @@item is set.
	Q_PROPERTY(qint32 y MEMBER mY NOTIFY yChanged);
	/// Defaults to 0. Does nothing if @@item is set.
	Q_PROPERTY(qint32 width MEMBER mWidth NOTIFY widthChanged);
	/// Defaults to 0. Does nothing if @@item is set.
	Q_PROPERTY(qint32 height MEMBER mHeight NOTIFY heightChanged);
	// clang-format off
	/// Corner radius for rounded rectangles. Only applies when @@shape is `Rect`. Defaults to 0.
	///
	/// Acts as the default for @@topLeftRadius, @@topRightRadius, @@bottomLeftRadius,
	/// and @@bottomRightRadius.
	///
	/// Window masks round radii down to whole pixels.
	Q_PROPERTY(qreal radius READ radius WRITE setRadius NOTIFY radiusChanged);
	/// Top-left corner radius. Only applies when @@shape is `Rect`.
	///
	/// Defaults to @@radius, and may be reset by assigning `undefined`.
	Q_PROPERTY(qreal topLeftRadius READ topLeftRadius WRITE setTopLeftRadius RESET resetTopLeftRadius NOTIFY topLeftRadiusChanged);
	/// Top-right corner radius. Only applies when @@shape is `Rect`.
	///
	/// Defaults to @@radius, and may be reset by assigning `undefined`.
	Q_PROPERTY(qreal topRightRadius READ topRightRadius WRITE setTopRightRadius RESET resetTopRightRadius NOTIFY topRightRadiusChanged);
	/// Bottom-left corner radius. Only applies when @@shape is `Rect`.
	///
	/// Defaults to @@radius, and may be reset by assigning `undefined`.
	Q_PROPERTY(qreal bottomLeftRadius READ bottomLeftRadius WRITE setBottomLeftRadius RESET resetBottomLeftRadius NOTIFY bottomLeftRadiusChanged);
	/// Bottom-right corner radius. Only applies when @@shape is `Rect`.
	///
	/// Defaults to @@radius, and may be reset by assigning `undefined`.
	Q_PROPERTY(qreal bottomRightRadius READ bottomRightRadius WRITE setBottomRightRadius RESET resetBottomRightRadius NOTIFY bottomRightRadiusChanged);
	// clang-format on

	/// Pixels to grow the finished region by on all sides, @@regions included. Defaults to 0.
	/// Negative values count as 0.
	///
	/// Areas cut out by @@regions shrink by the margin. A region that is itself cut out of its
	/// parent cuts out more.
	///
	/// For blur, this needs a compositor that masks blur by surface alpha (Hyprland's
	/// `ignore_alpha` layer rule), or blur shows outside the shape.
	Q_PROPERTY(qint32 margin READ margin WRITE setMargin NOTIFY marginChanged);

	/// Regions to apply on top of this region.
	///
	/// Regions can be nested to create a more complex region.
	/// For example this will create a square region with a cutout in the middle.
	/// ```qml
	/// Region {
	///   width: 100; height: 100;
	///
	///   Region {
	///     x: 50; y: 50;
	///     width: 50; height: 50;
	///     intersection: Intersection.Subtract
	///   }
	/// }
	/// ```
	Q_PROPERTY(QQmlListProperty<PendingRegion> regions READ regions);
	Q_CLASSINFO("DefaultProperty", "regions");
	QML_NAMED_ELEMENT(Region);

public:
	/// How closely a built region follows the painted shape.
	/// `Xor` children are built on the same bound, so their result is approximate.
	enum class Bound : quint8 {
		/// Integer rect and stepped corners, as used for input and visible masks.
		Exact,
		/// Every pixel is fully inside the shape.
		Inside,
		/// Every pixel the shape touches is covered.
		Outside,
	};

	explicit PendingRegion(QObject* parent = nullptr);

	void setItem(QQuickItem* item);

	[[nodiscard]] qreal radius() const;
	void setRadius(qreal radius);

	[[nodiscard]] qreal topLeftRadius() const;
	void setTopLeftRadius(qreal radius);
	void resetTopLeftRadius();

	[[nodiscard]] qreal topRightRadius() const;
	void setTopRightRadius(qreal radius);
	void resetTopRightRadius();

	[[nodiscard]] qreal bottomLeftRadius() const;
	void setBottomLeftRadius(qreal radius);
	void resetBottomLeftRadius();

	[[nodiscard]] qreal bottomRightRadius() const;
	void setBottomRightRadius(qreal radius);
	void resetBottomRightRadius();

	[[nodiscard]] qint32 margin() const;
	void setMargin(qint32 margin);

	QQmlListProperty<PendingRegion> regions();

	// Added to the shape, for a mask of many rects that is not made in QML.
	void setRects(const QRegion& rects);

	[[nodiscard]] bool empty() const;
	[[nodiscard]] QRegion build(Bound bound = Bound::Exact) const;
	[[nodiscard]] QRegion applyTo(QRegion& region, Bound bound = Bound::Exact) const;
	[[nodiscard]] QRegion applyTo(const QRect& rect, Bound bound = Bound::Exact) const;

	RegionShape::Enum mShape = RegionShape::Rect;
	Intersection::Enum mIntersection = Intersection::Combine;

signals:
	void shapeChanged();
	void intersectionChanged();
	void itemChanged();
	void xChanged();
	void yChanged();
	void widthChanged();
	void heightChanged();
	void radiusChanged();
	void topLeftRadiusChanged();
	void topRightRadiusChanged();
	void bottomLeftRadiusChanged();
	void bottomRightRadiusChanged();
	void marginChanged();
	void childrenChanged();

	/// Triggered when the region's geometry changes.
	///
	/// In some cases the region does not update automatically.
	/// In those cases you can emit this signal manually.
	void changed();

private slots:
	void onItemDestroyed();
	void onChildDestroyed();

private:
	[[nodiscard]] QRegion buildBounded(Bound bound) const;

	static void regionsAppend(QQmlListProperty<PendingRegion>* prop, PendingRegion* region);
	static PendingRegion* regionAt(QQmlListProperty<PendingRegion>* prop, qsizetype i);
	static void regionsClear(QQmlListProperty<PendingRegion>* prop);
	static qsizetype regionsCount(QQmlListProperty<PendingRegion>* prop);
	static void regionsRemoveLast(QQmlListProperty<PendingRegion>* prop);
	static void
	regionsReplace(QQmlListProperty<PendingRegion>* prop, qsizetype i, PendingRegion* region);

	void connectChild(PendingRegion* child) const;

	enum CornerOverride : quint8 {
		TopLeft = 0b1,
		TopRight = 0b10,
		BottomLeft = 0b100,
		BottomRight = 0b1000,
	};

	QQuickItem* mItem = nullptr;

	qint32 mX = 0;
	qint32 mY = 0;
	qint32 mWidth = 0;
	qint32 mHeight = 0;
	qreal mRadius = 0;
	qreal mTopLeftRadius = 0;
	qreal mTopRightRadius = 0;
	qreal mBottomLeftRadius = 0;
	qreal mBottomRightRadius = 0;
	quint8 mCornerOverrides = 0;
	qint32 mMargin = 0;

	QRegion mRects;
	QList<PendingRegion*> mRegions;
};
