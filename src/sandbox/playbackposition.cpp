#include "playbackposition.hpp"

#include <qminmax.h>
#include <qobject.h>
#include <qtmetamacros.h>
#include <qtypes.h>

namespace qs::sandbox {

PlaybackPosition::PlaybackPosition(QObject* parent): QObject(parent) { this->since.start(); }

qreal PlaybackPosition::position() const {
	const auto passed = static_cast<qreal>(this->since.elapsed()) / 1000 * this->mSpeed;
	const auto position = this->known + (this->mPlaying ? passed : 0);
	return this->mDuration > 0 ? qMin(position, this->mDuration) : position;
}

void PlaybackPosition::locate(qreal position) {
	this->known = position;
	this->since.start();
	emit this->positionChanged();
}

void PlaybackPosition::setPosition(qreal position) {
	this->locate(position);
	emit this->positionSet(position);
}

void PlaybackPosition::setPlaying(bool playing) {
	if (playing == this->mPlaying) return;
	this->known = this->position();
	this->since.start();
	this->mPlaying = playing;
	emit this->playingChanged();
	emit this->positionChanged();
}

void PlaybackPosition::setSpeed(qreal speed) {
	if (speed == this->mSpeed) return;
	this->known = this->position();
	this->since.start();
	this->mSpeed = speed;
	emit this->speedChanged();
	emit this->positionChanged();
}

} // namespace qs::sandbox
