#pragma once

#include <qobject.h>
#include <qtmetamacros.h>

class TestPlaybackPosition: public QObject {
	Q_OBJECT;

private slots:
	static void movesWhilePlaying();
	static void staysWherePaused();
	static void tellsOfJumps();
};
