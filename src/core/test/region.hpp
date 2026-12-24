#pragma once

#include <qobject.h>
#include <qtmetamacros.h>

class TestRegion: public QObject {
	Q_OBJECT;

private slots:
	static void marginGrowsAllSides_data(); // NOLINT(readability-identifier-naming)
	static void marginGrowsAllSides();
	static void marginLimits();
	static void marginWithChildren();
	static void replacedChild();
	static void destroyedChild();
};
