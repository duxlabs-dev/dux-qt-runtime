#pragma once

#include <qobject.h>
#include <qtmetamacros.h>

class TestLazyLoader: public QObject {
	Q_OBJECT;

private slots:
	static void waitsForComponent();
	static void cancelWhileWaiting_data(); // NOLINT(readability-identifier-naming)
	static void cancelWhileWaiting();
	static void cancelWhileIncubating_data(); // NOLINT(readability-identifier-naming)
	static void cancelWhileIncubating();
	static void cancelFromLoadingChanged();
	static void activateFromLoadingChanged();
	static void reactivateFromItemChanged();
	static void readingItemKeepsPreload();
	static void replaceWhileWaiting();
	static void replaceWhileIncubating();
	static void destroyComponentWhileWaiting();
	static void retryAfterFailure();
	static void freesSourceComponent();
};
