#pragma once

#include <qelapsedtimer.h>
#include <qobject.h>
#include <qqmlintegration.h>
#include <qtmetamacros.h>
#include <qtypes.h>

namespace qs::sandbox {

///! Where a track is, counted from where it was last known to be.
/// For a stand-in of a media player in a worker, which is told where a track is when it jumps and
/// not while it plays.
///
/// As with @@Quickshell.Services.Mpris.MprisPlayer.position, reading @@position always returns the
/// current one, and nothing tells of it while the track just plays. Emit `positionChanged()` to
/// have bindings read it again.
class PlaybackPosition: public QObject {
	Q_OBJECT;
	// clang-format off
	/// The current position in seconds. Writing it emits @@positionSet(s).
	Q_PROPERTY(qreal position READ position WRITE setPosition NOTIFY positionChanged);
	/// If the track plays.
	Q_PROPERTY(bool playing READ playing WRITE setPlaying NOTIFY playingChanged);
	/// How many seconds of the track pass in one second. Defaults to 1.
	Q_PROPERTY(qreal speed READ speed WRITE setSpeed NOTIFY speedChanged);
	/// Where the track ends, in seconds, or 0 if that is not known.
	Q_PROPERTY(qreal duration MEMBER mDuration NOTIFY durationChanged);
	// clang-format on
	QML_ELEMENT;

public:
	explicit PlaybackPosition(QObject* parent = nullptr);

	/// Tells where the track is now. Unlike writing @@position, this does not emit
	/// @@positionSet(s).
	Q_INVOKABLE void locate(qreal position);

	[[nodiscard]] qreal position() const;
	void setPosition(qreal position);
	[[nodiscard]] bool playing() const { return this->mPlaying; }
	void setPlaying(bool playing);
	[[nodiscard]] qreal speed() const { return this->mSpeed; }
	void setSpeed(qreal speed);

signals:
	/// @@position was written.
	void positionSet(qreal position);
	void positionChanged();
	void playingChanged();
	void speedChanged();
	void durationChanged();

private:
	// Where it was at `since`.
	qreal known = 0;
	QElapsedTimer since;
	bool mPlaying = false;
	qreal mSpeed = 1;
	qreal mDuration = 0;
};

} // namespace qs::sandbox
