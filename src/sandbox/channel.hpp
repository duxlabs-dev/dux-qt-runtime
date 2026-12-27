#pragma once

#include <qbytearray.h>
#include <qelapsedtimer.h>
#include <qjsonobject.h>
#include <qobject.h>
#include <qsocketnotifier.h>
#include <qtclasshelpermacros.h>
#include <qtmetamacros.h>
#include <qtypes.h>

namespace qs::sandbox {

// JSON objects over a stream socket, each prefixed with its length as a little endian u32.
// The host and the worker both use it; the peer is not trusted to keep to the limits.
class Channel: public QObject {
	Q_OBJECT;

public:
	static constexpr quint32 MAX_MESSAGE = 4 * 1024 * 1024;
	static constexpr qsizetype MAX_QUEUED = static_cast<qsizetype>(16) * 1024 * 1024;

	// Takes ownership of fd.
	explicit Channel(int fd, QObject* parent = nullptr);
	~Channel() override;
	Q_DISABLE_COPY_MOVE(Channel);

	[[nodiscard]] bool isOpen() const { return this->fd != -1; }
	// Closes the channel if the peer sends more than this in one second. 0 for no limit.
	void setReceiveLimit(qsizetype bytes, int messages);
	void send(const QJsonObject& message);
	void close();
	// Bytes the peer has yet to take.
	[[nodiscard]] qsizetype queued() const { return this->writeBuffer.size(); }
	// Bytes the message being delivered was sent as.
	[[nodiscard]] qsizetype messageSize() const { return this->currentSize; }

	// For the worker's bootstrap, before an event loop exists.
	static bool readBlocking(int fd, QJsonObject& message);
	static bool writeBlocking(int fd, const QJsonObject& message);

signals:
	void message(const QJsonObject& message);
	// The peer hung up, broke the framing or stopped reading.
	void closed();
	// The peer has taken everything that was queued.
	void drained();

private slots:
	void onReadable();
	void onWritable();

private:
	void fail();

	int fd;
	QSocketNotifier* readNotifier;
	QSocketNotifier* writeNotifier;
	QByteArray readBuffer;
	QByteArray writeBuffer;
	qsizetype byteLimit = 0;
	int messageLimit = 0;
	qsizetype windowBytes = 0;
	int windowMessages = 0;
	qsizetype currentSize = 0;
	QElapsedTimer window;
};

} // namespace qs::sandbox
