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
#include <sys/poll.h>
#include <sys/socket.h>
#include <unistd.h>

#include "../core/logcat.hpp"
#include "sentfiles.hpp"

namespace qs::sandbox {

namespace {
QS_LOGGING_CATEGORY(logChannel, "quickshell.sandbox.channel", QtWarningMsg);

// Values of a message, and of all in a second. Each takes far more memory and time here than the
// two bytes it can be sent as.
constexpr qsizetype MAX_VALUES = 128LL * 1024;
constexpr qsizetype MAX_VALUES_PER_SECOND = 2 * MAX_VALUES;
// A buffer keeps no more room than this once it is empty.
constexpr qsizetype KEPT = 256LL * 1024;

// About how many values there are in it.
qsizetype countValues(const QByteArray& payload) {
	qsizetype count = 0;
	auto inString = false;

	for (qsizetype i = 0; i < payload.size(); i++) {
		const auto c = payload.at(i);
		if (inString && c == '\\') i++;
		else if (c == '"') inString = !inString;
		else if (!inString && (c == ',' || c == '[' || c == '{')) count++;
	}

	return count;
}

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

bool Channel::send(const QJsonObject& message) {
	if (this->fd == -1 || this->sendsNoMore) return true;

	const auto data = frame(message);
	if (data.size() - 4 > MAX_MESSAGE) {
		qCWarning(logChannel) << "Dropping a message over the size limit:" << data.size();
		return false;
	}

	if (this->writeBuffer.size() + data.size() > MAX_QUEUED) {
		qCWarning(logChannel) << "Peer stopped reading, closing the channel.";
		this->fail();
		return true;
	}

	this->writeBuffer.append(data);
	this->onWritable();
	return true;
}

void Channel::flush(int timeout) {
	QElapsedTimer timer;
	timer.start();

	while (this->fd != -1 && !this->writeBuffer.isEmpty()) {
		const auto left = timeout - timer.elapsed();
		pollfd poll = {.fd = this->fd, .events = POLLOUT, .revents = 0};
		if (left <= 0 || ::poll(&poll, 1, static_cast<int>(left)) == 0) return;
		this->onWritable();
	}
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

			if (errno != EPIPE && errno != ECONNRESET) {
				this->fail();
				return;
			}

			// It hung up. What it said before that is told first.
			this->sendsNoMore = true;
			this->writeBuffer.clear();
			break;
		}

		this->writeBuffer.remove(0, count);
	}

	if (this->fd == -1) return;
	this->writeNotifier->setEnabled(!this->writeBuffer.isEmpty());
	if (this->writeBuffer.isEmpty() && this->writeBuffer.capacity() > KEPT) this->writeBuffer = {};
	if (hadQueue && this->writeBuffer.isEmpty()) emit this->drained();
}

// Reads once each time. A peer that never stops sending is read again after everything else
// that waits on the event loop had its turn.
void Channel::onReadable() { this->receive(); }

void Channel::receiveRest() {
	while (this->fd != -1 && this->receive()) {}
}

bool Channel::receive() {
	std::array<char, 65536> chunk {};
	auto files = false;
	const auto count = qs::sandbox::receive(this->fd, chunk.data(), chunk.size(), files);

	if (count == -1) {
		if (errno == EINTR) return true;
		if (errno != EAGAIN && errno != EWOULDBLOCK) this->fail();
		return false;
	}

	if (files) qCWarning(logChannel) << "Peer sent files, closing the channel.";

	if (count == 0 || files) {
		this->fail();
		return false;
	}

	if (this->byteLimit > 0 && this->window.elapsed() >= 1000) {
		this->window.restart();
		this->windowBytes = 0;
		this->windowMessages = 0;
		this->windowValues = 0;
	}

	this->readBuffer.append(chunk.data(), count);

	while (this->fd != -1 && this->readBuffer.size() >= 4) {
		const auto length = qFromLittleEndian<quint32>(this->readBuffer.constData());

		if (length > MAX_MESSAGE) {
			qCWarning(logChannel) << "Peer sent a message over the size limit:" << length;
			this->fail();
			return false;
		}

		if (this->readBuffer.size() - 4 < length) break;

		// Counted before it is looked at: a message over the limit is not parsed.
		if (this->byteLimit > 0) {
			this->windowBytes += length;

			if (++this->windowMessages > this->messageLimit || this->windowBytes > this->byteLimit) {
				qCWarning(logChannel) << "Peer is sending faster than allowed, closing the channel.";
				this->fail();
				return false;
			}
		}

		const auto payload = this->readBuffer.mid(4, length);

		if (this->byteLimit > 0) {
			const auto values = countValues(payload);
			this->windowValues += values;

			if (values > MAX_VALUES || this->windowValues > MAX_VALUES_PER_SECOND) {
				qCWarning(logChannel) << "Peer is sending too many values, closing the channel.";
				this->fail();
				return false;
			}
		}

		QJsonObject message;
		const auto ok = parse(payload, message);
		this->readBuffer.remove(0, 4 + static_cast<qsizetype>(length));

		if (!ok) {
			qCWarning(logChannel) << "Peer sent a message that is not a JSON object.";
			this->fail();
			return false;
		}

		this->currentSize = length;
		emit this->message(message);
	}

	if (this->readBuffer.isEmpty() && this->readBuffer.capacity() > KEPT) this->readBuffer = {};
	return true;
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
