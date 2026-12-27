#pragma once

#include <qobject.h>
#include <qtmetamacros.h>

class TestChannel: public QObject {
	Q_OBJECT;

private slots:
	static void roundTrip();
	static void splitFrames();
	static void oversizedFrame();
	static void malformedPayload();
	static void yieldsBetweenReads();
	static void receiveLimit_data(); // NOLINT(readability-identifier-naming)
	static void receiveLimit();
	static void peerStopsReading();
	static void peerHangup();
};
