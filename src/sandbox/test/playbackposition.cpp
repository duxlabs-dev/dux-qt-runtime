#include "playbackposition.hpp"

#include <qobject.h>
#include <qsignalspy.h>
#include <qtest.h>
#include <qtestcase.h>
#include <qtestsupport_core.h>

#include "../playbackposition.hpp"

using qs::sandbox::PlaybackPosition;

// Whoever reads the position gets the current one, and nobody is woken up for it.
void TestPlaybackPosition::movesWhilePlaying() {
	PlaybackPosition track;
	track.setProperty("duration", 60);
	track.setPlaying(true);
	track.setSpeed(2);
	track.locate(10);

	const QSignalSpy changed(&track, &PlaybackPosition::positionChanged);
	QTest::qWait(300);
	QVERIFY(track.position() >= 10.5);
	QVERIFY(track.position() < 30);
	QCOMPARE(changed.count(), 0);

	track.locate(59.9);
	QTest::qWait(300);
	QCOMPARE(track.position(), 60);
}

void TestPlaybackPosition::staysWherePaused() {
	PlaybackPosition track;
	track.setPlaying(true);
	track.locate(10);
	QTest::qWait(100);

	track.setPlaying(false);
	const auto paused = track.position();
	QVERIFY(paused >= 10.05);
	QTest::qWait(100);
	QCOMPARE(track.position(), paused);

	track.setPlaying(true);
	QVERIFY(track.position() < paused + 0.09);
}

// The shell is only asked to move the track for a position that the plugin set.
void TestPlaybackPosition::tellsOfJumps() {
	PlaybackPosition track;
	const QSignalSpy changed(&track, &PlaybackPosition::positionChanged);
	const QSignalSpy set(&track, &PlaybackPosition::positionSet);

	track.locate(10);
	QCOMPARE(changed.count(), 1);
	QCOMPARE(set.count(), 0);

	track.setPosition(20);
	QCOMPARE(changed.count(), 2);
	QCOMPARE(set.count(), 1);
	QCOMPARE(set.at(0).at(0).toReal(), 20);
}

QTEST_GUILESS_MAIN(TestPlaybackPosition);
