#include "region.hpp"
#include <limits>
#include <memory>

#include <qobject.h>
#include <qrect.h>
#include <qregion.h>
#include <qsignalspy.h>
#include <qtest.h>
#include <qtestcase.h>
#include <qtypes.h>

#include "../region.hpp"

namespace {

void setGeometry(PendingRegion& region, const QRect& rect) {
	region.setProperty("x", rect.x());
	region.setProperty("y", rect.y());
	region.setProperty("width", rect.width());
	region.setProperty("height", rect.height());
}

} // namespace

void TestRegion::marginGrowsAllSides_data() {
	QTest::addColumn<qint32>("margin");
	for (auto margin: {1, 2, 3, 5, 8, 15}) QTest::addRow("%d", margin) << margin;
}

void TestRegion::marginGrowsAllSides() {
	QFETCH(const qint32, margin);
	PendingRegion region;
	setGeometry(region, QRect(-4, 7, 40, 30));
	region.setProperty("radius", 12);
	const auto original = region.build();

	QRegion expected;
	for (auto y = -margin; y <= margin; y++) {
		for (auto x = -margin; x <= margin; x++) expected += original.translated(x, y);
	}

	const auto changed = QSignalSpy(&region, &PendingRegion::changed);
	region.setMargin(margin);
	QCOMPARE(changed.count(), 1);
	QCOMPARE(region.build(), expected);
}

void TestRegion::marginLimits() {
	PendingRegion region;
	region.setMargin(5);
	QVERIFY(region.build().isEmpty());
	QVERIFY(region.build(PendingRegion::Bound::Inside).isEmpty());

	setGeometry(region, QRect(0, 0, 10, 10));
	region.setMargin(-4);
	QCOMPARE(region.margin(), 0);
	QCOMPARE(region.build(), QRegion(0, 0, 10, 10));

	region.setMargin(std::numeric_limits<qint32>::max());
	QVERIFY(region.build().contains(QRect(-1000, -1000, 2010, 2010)));
}

void TestRegion::marginWithChildren() {
	PendingRegion parent;
	PendingRegion child;
	setGeometry(parent, QRect(0, 0, 30, 30));
	setGeometry(child, QRect(10, 10, 10, 10));
	child.mIntersection = Intersection::Subtract;
	auto children = parent.regions();
	children.append(&children, &child);

	child.setMargin(2);
	QCOMPARE(parent.build(), QRegion(0, 0, 30, 30) - QRegion(8, 8, 14, 14));

	child.setMargin(0);
	parent.setMargin(2);
	QCOMPARE(parent.build(), QRegion(-2, -2, 34, 34) - QRegion(12, 12, 6, 6));
}

void TestRegion::replacedChild() {
	PendingRegion parent;
	PendingRegion first;
	auto second = std::make_unique<PendingRegion>();
	setGeometry(*second, QRect(0, 0, 10, 10));
	auto children = parent.regions();
	children.append(&children, &first);
	children.replace(&children, 0, second.get());

	const auto changed = QSignalSpy(&parent, &PendingRegion::changed);
	second->setMargin(1);
	QCOMPARE(changed.count(), 1);
	QCOMPARE(parent.build(), QRegion(-1, -1, 12, 12));

	second.reset();
	QCOMPARE(changed.count(), 2);
	QVERIFY(parent.build().isEmpty());
}

void TestRegion::destroyedChild() {
	PendingRegion parent;
	auto child = std::make_unique<PendingRegion>();
	setGeometry(*child, QRect(0, 0, 10, 10));
	auto children = parent.regions();
	children.append(&children, child.get());

	const auto changed = QSignalSpy(&parent, &PendingRegion::changed);
	child.reset();
	QCOMPARE(changed.count(), 1);
	QVERIFY(parent.build().isEmpty());
}

QTEST_MAIN(TestRegion);
