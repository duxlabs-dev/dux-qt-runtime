#pragma once

#include <qobject.h>
#include <qtmetamacros.h>

class TestNetProxy: public QObject {
	Q_OBJECT;

private slots:
	static void hosts();
	static void connectRequests();
	static void addresses();
	static void nearbyAddresses();
	static void workerSocketIgnored();
	static void refusals_data(); // NOLINT(readability-identifier-naming)
	static void refusals();
	static void connectionLimits();
	static void connectionsPerMinute();
	static void lookups();
	static void relay();
	static void goneBeforeTheirTurn();
	static void nextAddress();
	static void farEndCloses();
};
