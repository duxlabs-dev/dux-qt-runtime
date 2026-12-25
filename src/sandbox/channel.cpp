#include "channel.hpp"
#include <array>
#include <cerrno>
#include <cstddef>

#include <fcntl.h>
#include <qbytearray.h>
#include <qendian.h>
#include <qjsondocument.h>
#include <qjsonobject.h>
#include <qlogging.h>
#include <qloggingcategory.h>
#include <qobject.h>
#include <qsocketnotifier.h>
#include <qtmetamacros.h>
#include <qtypes.h>
#include <sys/socket.h>
#include <unistd.h>

#include "../core/logcat.hpp"

namespace qs::sandbox {

namespace {
QS_LOGGING_CATEGORY(logChannel, "quickshell.sandbox.channel", QtWarningMsg);

QByteArray frame(const QJsonObject& message) {
	const auto payload = QJsonDocument(message).toJson(QJsonDocument::Compact);
	QByteArray data;
	data.resize(4);
	qToLittleEndian(static_cast<quint32>(payload.size()), data.data());
	data.append(payload);
	return data;
}

bool parse(const QByteArray& payload, QJsonObject& message) {
	const auto document = QJsonDocument::fromJson(payload);
	if (!document.isObject()) return false;
	message = document.object();
	return true;
}

bool readAll(int fd, char* data, qsizetype length) {
	while (length > 0) {
		const auto count = ::read(fd, data, static_cast<size_t>(length));
		if (count == -1 && errno == EINTR) continue;
		if (count <= 0) return false;
		data += count; // NOLINT(cppcoreguidelines-pro-bounds-pointer-arithmetic)
		length -= count;
	}

	return true;
}

bool writeAll(int fd, const char* data, qsizetype length) {
	auto isSocket = true;

	while (length > 0) {
		const auto count = isSocket ? ::send(fd, data, static_cast<size_t>(length), MSG_NOSIGNAL)
		                            : ::write(fd, data, static_cast<size_t>(length));

		if (count == -1 && errno == ENOTSOCK && isSocket) {
			isSocket = false;
			continue;
		}

		if (count == -1 && errno == EINTR) continue;
		if (count <= 0) return false;
		data += count; // NOLINT(cppcoreguidelines-pro-bounds-pointer-arithmetic)
		length -= count;
	}

	return true;
}
} // namespace

Channel::Channel(int fd, QObject* parent)
    : QObject(parent)
    , fd(fd)
    , readNotifier(new QSocketNotifier(fd, QSocketNotifier::Read, this))
    , writeNotifier(new QSocketNotifier(fd, QSocketNotifier::Write, this)) {
	const auto flags = fcntl(fd, F_GETFL);
	fcntl(fd, F_SETFL, flags | O_NONBLOCK); // NOLINT(bugprone-signed-bitwise)
	fcntl(fd, F_SETFD, FD_CLOEXEC);

	this->writeNotifier->setEnabled(false);

	QObject::connect(this->readNotifier, &QSocketNotifier::activated, this, &Channel::onReadable);
	QObject::connect(this->writeNotifier, &QSocketNotifier::activated, this, &Channel::onWritable);
}

Channel::~Channel() { this->close(); }

void Channel::setReceiveLimit(qsizetype bytes, int messages) {
	this->byteLimit = bytes;
	this->messageLimit = messages;
	this->window.start();
}

void Channel::close() {
	if (this->fd == -1) return;
	this->readNotifier->setEnabled(false);
	this->writeNotifier->setEnabled(false);
	::close(this->fd);
	this->fd = -1;
	this->readBuffer.clear();
	this->writeBuffer.clear();
}

void Channel::fail() {
	if (this->fd == -1) return;
	this->close();
	emit this->closed();
}

void Channel::send(const QJsonObject& message) {
	if (this->fd == -1) return;

	const auto data = frame(message);
	if (data.size() - 4 > MAX_MESSAGE) {
		qCWarning(logChannel) << "Dropping a message over the size limit:" << data.size();
		return;
	}

	if (this->writeBuffer.size() + data.size() > MAX_QUEUED) {
		qCWarning(logChannel) << "Peer stopped reading, closing the channel.";
		this->fail();
		return;
	}

	this->writeBuffer.append(data);
	this->onWritable();
}

void Channel::onWritable() {
	const auto hadQueue = this->writeNotifier->isEnabled();

	while (this->fd != -1 && !this->writeBuffer.isEmpty()) {
		const auto count = ::send(
		    this->fd,
		    this->writeBuffer.constData(),
		    static_cast<size_t>(this->writeBuffer.size()),
		    MSG_NOSIGNAL
		);

		if (count == -1) {
			if (errno == EINTR) continue;
			if (errno == EAGAIN || errno == EWOULDBLOCK) break;
			this->fail();
			return;
		}

		this->writeBuffer.remove(0, count);
	}

	if (this->fd == -1) return;
	this->writeNotifier->setEnabled(!this->writeBuffer.isEmpty());
	if (hadQueue && this->writeBuffer.isEmpty()) emit this->drained();
}

// Reads once each time. A peer that never stops sending is read again after everything else
// that waits on the event loop had its turn.
void Channel::onReadable() {
	std::array<char, 65536> chunk {};
	const auto count = ::read(this->fd, chunk.data(), chunk.size());

	if (count == -1) {
		if (errno != EINTR && errno != EAGAIN && errno != EWOULDBLOCK) this->fail();
		return;
	}

	if (count == 0) {
		this->fail();
		return;
	}

	if (this->byteLimit > 0 && this->window.elapsed() >= 1000) {
		this->window.restart();
		this->windowBytes = 0;
		this->windowMessages = 0;
	}

	this->readBuffer.append(chunk.data(), count);

	while (this->fd != -1 && this->readBuffer.size() >= 4) {
		const auto length = qFromLittleEndian<quint32>(this->readBuffer.constData());

		if (length > MAX_MESSAGE) {
			qCWarning(logChannel) << "Peer sent a message over the size limit:" << length;
			this->fail();
			return;
		}

		if (this->readBuffer.size() - 4 < length) break;

		// Counted before it is looked at: a message over the limit is not parsed.
		if (this->byteLimit > 0) {
			this->windowBytes += length;

			if (++this->windowMessages > this->messageLimit || this->windowBytes > this->byteLimit) {
				qCWarning(logChannel) << "Peer is sending faster than allowed, closing the channel.";
				this->fail();
				return;
			}
		}

		QJsonObject message;
		const auto ok = parse(this->readBuffer.mid(4, length), message);
		this->readBuffer.remove(0, 4 + static_cast<qsizetype>(length));

		if (!ok) {
			qCWarning(logChannel) << "Peer sent a message that is not a JSON object.";
			this->fail();
			return;
		}

		this->currentSize = length;
		emit this->message(message);
	}
}

bool Channel::readBlocking(int fd, QJsonObject& message) {
	std::array<char, 4> header {};
	if (!readAll(fd, header.data(), 4)) return false;

	const auto length = qFromLittleEndian<quint32>(header.data());
	if (length > MAX_MESSAGE) return false;

	QByteArray payload;
	payload.resize(length);
	if (!readAll(fd, payload.data(), payload.size())) return false;

	return parse(payload, message);
}

bool Channel::writeBlocking(int fd, const QJsonObject& message) {
	const auto data = frame(message);
	return writeAll(fd, data.constData(), data.size());
}

} // namespace qs::sandbox
