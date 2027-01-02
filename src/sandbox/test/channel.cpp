#include "channel.hpp"
#include <array>
#include <cstddef>
#include <cstring>
#include <thread>

#include <qbytearray.h>
#include <qcoreapplication.h>
#include <qendian.h>
#include <qjsonarray.h>
#include <qjsonobject.h>
#include <qlogging.h>
#include <qnamespace.h>
#include <qscopeguard.h>
#include <qsignalspy.h>
#include <qstring.h>
#include <qtest.h>
#include <qtestcase.h>
#include <qtypes.h>
#include <sys/resource.h>
#include <sys/socket.h>
#include <unistd.h>

#include "../channel.hpp"

using qs::sandbox::Channel;

// The channel only needs core for its logging category.
namespace qs::log {
// NOLINTNEXTLINE(misc-use-internal-linkage)
void initLogCategoryLevel(const char* /*name*/, QtMsgType /*defaultLevel*/) {}
} // namespace qs::log

namespace {
std::array<int, 2> socketPair() {
	std::array<int, 2> fds {};
	if (socketpair(AF_UNIX, SOCK_STREAM, 0, fds.data()) != 0) qFatal("socketpair failed");
	return fds;
}

QByteArray header(quint32 length) {
	QByteArray data(4, 0);
	qToLittleEndian(length, data.data());
	return data;
}

void writeRaw(int fd, const QByteArray& data) {
	QCOMPARE(write(fd, data.constData(), static_cast<size_t>(data.size())), data.size());
}
} // namespace

void TestChannel::roundTrip() {
	auto fds = socketPair();
	auto a = Channel(fds.at(0));
	const auto b = Channel(fds.at(1));

	auto received = QSignalSpy(&b, &Channel::message);
	a.send({{"t", "call"}, {"id", 7}});
	a.send({{"t", "message"}, {"name", QString(100000, 'x')}});

	QTRY_COMPARE(received.count(), 2);
	QCOMPARE(received.at(0).at(0).toJsonObject().value("id").toInt(), 7);
	QCOMPARE(received.at(1).at(0).toJsonObject().value("name").toString().size(), 100000);
}

void TestChannel::splitFrames() {
	auto fds = socketPair();
	const auto channel = Channel(fds.at(0));
	auto received = QSignalSpy(&channel, &Channel::message);

	const QByteArray payload = R"({"t":"x"})";
	const auto frame = header(static_cast<quint32>(payload.size())) + payload;

	writeRaw(fds.at(1), frame.left(2));
	QCoreApplication::processEvents();
	writeRaw(fds.at(1), frame.mid(2, 5));
	QCoreApplication::processEvents();
	QCOMPARE(received.count(), 0);
	writeRaw(fds.at(1), frame.mid(7));
	QTRY_COMPARE(received.count(), 1);

	writeRaw(fds.at(1), frame + frame);
	QTRY_COMPARE(received.count(), 3);
	close(fds.at(1));
}

void TestChannel::oversizedFrame() {
	auto fds = socketPair();
	const auto channel = Channel(fds.at(0));
	auto received = QSignalSpy(&channel, &Channel::message);
	auto closed = QSignalSpy(&channel, &Channel::closed);

	writeRaw(fds.at(1), header(Channel::MAX_MESSAGE + 1));
	QTRY_COMPARE(closed.count(), 1);
	QCOMPARE(received.count(), 0);
	QVERIFY(!channel.isOpen());
	close(fds.at(1));
}

void TestChannel::malformedPayload() {
	auto fds = socketPair();
	const auto channel = Channel(fds.at(0));
	auto received = QSignalSpy(&channel, &Channel::message);
	auto closed = QSignalSpy(&channel, &Channel::closed);

	const QByteArray payload = "[1,2,3]";
	writeRaw(fds.at(1), header(static_cast<quint32>(payload.size())) + payload);
	QTRY_COMPARE(closed.count(), 1);
	QCOMPARE(received.count(), 0);
	close(fds.at(1));
}

// A peer that never stops sending must not starve the event loop.
void TestChannel::yieldsBetweenReads() {
	auto fds = socketPair();
	auto channel = Channel(fds.at(0));
	auto received = QSignalSpy(&channel, &Channel::message);

	const QByteArray payload = R"({"t":"x"})";
	const auto frame = header(static_cast<quint32>(payload.size())) + payload;
	const auto frames = frame.repeated(100000);
	const auto sent =
	    send(fds.at(1), frames.constData(), static_cast<size_t>(frames.size()), MSG_DONTWAIT);
	const auto whole = static_cast<qsizetype>(sent / frame.size());
	// More than one read takes.
	QVERIFY(sent > 65536 + frame.size());

	qsizetype receivedAtYield = -1;

	QObject::connect(
	    &channel,
	    &Channel::message,
	    &channel,
	    [&] {
		    if (receivedAtYield == -1) receivedAtYield = received.count();
	    },
	    Qt::QueuedConnection
	);

	QTRY_COMPARE(received.count(), whole);
	QVERIFY(receivedAtYield > 0 && receivedAtYield < whole);
	close(fds.at(1));
}

void TestChannel::receiveLimit_data() {
	const auto payload = QByteArray(R"({"t":"x"})").size();
	QTest::addColumn<qsizetype>("bytes");
	QTest::addColumn<int>("messages");
	QTest::newRow("messages") << payload * 1000 << 10;
	QTest::newRow("bytes") << payload * 10 << 1000;
}

void TestChannel::receiveLimit() {
	QFETCH(const qsizetype, bytes);
	QFETCH(const int, messages);
	auto fds = socketPair();
	auto channel = Channel(fds.at(0));
	channel.setReceiveLimit(bytes, messages);
	auto received = QSignalSpy(&channel, &Channel::message);
	auto closed = QSignalSpy(&channel, &Channel::closed);

	const QByteArray payload = R"({"t":"x"})";
	const auto frame = header(static_cast<quint32>(payload.size())) + payload;
	writeRaw(fds.at(1), frame.repeated(11));
	QTRY_COMPARE(closed.count(), 1);
	QCOMPARE(received.count(), 10);
	close(fds.at(1));
}

// Two bytes a value on the way, and a hundred times that once parsed.
void TestChannel::manyValues() {
	auto fds = socketPair();
	auto channel = Channel(fds.at(0));
	channel.setReceiveLimit(16LL * 1024 * 1024, 1000);
	auto peer = Channel(fds.at(1));
	auto received = QSignalSpy(&channel, &Channel::message);
	auto closed = QSignalSpy(&channel, &Channel::closed);

	// Text has commas too.
	peer.send({{"text", QString(1000000, ',') + "\"["}});
	QTRY_COMPARE(received.count(), 1);

	QJsonArray values;
	for (auto i = 0; i < 200000; i++) values.append(0);
	peer.send({{"values", values}});
	QTRY_COMPARE(closed.count(), 1);
	QCOMPARE(received.count(), 1);
}

void TestChannel::sentFiles_data() {
	QTest::addColumn<bool>("threads");
	QTest::newRow("on a thread") << true;
	QTest::newRow("no thread to be had") << false;
}

// Nobody sends files here, and closing one can take as long as its sender likes.
void TestChannel::sentFiles() {
	QFETCH(const bool, threads);
	if (!threads && geteuid() == 0) QSKIP("root has no limit on threads");
	auto fds = socketPair();
	const auto channel = Channel(fds.at(0));
	auto closed = QSignalSpy(&channel, &Channel::closed);
	auto pipe = socketPair();

	char byte = 0;
	iovec io = {.iov_base = &byte, .iov_len = 1}; // NOLINT(misc-include-cleaner)
	std::array<char, CMSG_SPACE(sizeof(int))> control {};
	msghdr message = {};
	message.msg_iov = &io;
	message.msg_iovlen = 1;
	message.msg_control = control.data();
	message.msg_controllen = control.size();
	auto* header = CMSG_FIRSTHDR(&message);
	header->cmsg_level = SOL_SOCKET; // NOLINT(misc-include-cleaner)
	header->cmsg_type = SCM_RIGHTS;
	header->cmsg_len = CMSG_LEN(sizeof(int));
	memcpy(CMSG_DATA(header), &pipe.at(1), sizeof(int)); // NOLINT
	QCOMPARE(sendmsg(fds.at(1), &message, 0), 1);
	close(pipe.at(1));

	rlimit before {};
	QCOMPARE(getrlimit(RLIMIT_NPROC, &before), 0);
	const auto restore = qScopeGuard([&] { setrlimit(RLIMIT_NPROC, &before); });
	const rlimit none = {.rlim_cur = 0, .rlim_max = before.rlim_max};
	if (!threads) QCOMPARE(setrlimit(RLIMIT_NPROC, &none), 0);

	QTRY_COMPARE(closed.count(), 1);
	// The copy that was sent is closed as well.
	QTRY_COMPARE(recv(pipe.at(0), &byte, 1, MSG_DONTWAIT), 0);
	close(pipe.at(0));
	close(fds.at(1));
}

void TestChannel::tooLarge() {
	auto fds = socketPair();
	auto a = Channel(fds.at(0));
	const auto b = Channel(fds.at(1));
	auto received = QSignalSpy(&b, &Channel::message);

	QVERIFY(!a.send({{"t", QString(Channel::MAX_MESSAGE, 'x')}}));
	QVERIFY(a.send({{"t", "next"}}));
	QTRY_COMPARE(received.count(), 1);
	QCOMPARE(received.at(0).at(0).toJsonObject().value("t").toString(), "next");
}

// More than the socket takes at once, and no event loop any more.
void TestChannel::flushes() {
	auto fds = socketPair();
	auto channel = Channel(fds.at(0));
	QVERIFY(channel.send({{"t", QString(3000000, 'x')}}));
	QVERIFY(channel.queued() > 0);

	QJsonObject message;
	auto reader = std::thread([&] { Channel::readBlocking(fds.at(1), message); });
	channel.flush(5000);
	channel.close();
	reader.join();
	close(fds.at(1));
	QCOMPARE(message.value("t").toString().size(), 3000000);

	// Nobody reads this one.
	fds = socketPair();
	auto unread = Channel(fds.at(0));
	unread.send({{"t", QString(3000000, 'x')}});
	unread.flush(50);
	QVERIFY(unread.queued() > 0);
	close(fds.at(1));
}

void TestChannel::peerStopsReading() {
	auto fds = socketPair();
	auto channel = Channel(fds.at(0));
	auto closed = QSignalSpy(&channel, &Channel::closed);

	const auto text = QString(Channel::MAX_MESSAGE / 4, 'x');
	const auto most = Channel::MAX_QUEUED / text.size() + 2;
	for (auto i = 0; i < most && channel.isOpen(); i++) channel.send({{"t", text}});
	QCOMPARE(closed.count(), 1);
	close(fds.at(1));
}

void TestChannel::peerHangup() {
	auto fds = socketPair();
	const auto channel = Channel(fds.at(0));
	auto closed = QSignalSpy(&channel, &Channel::closed);

	close(fds.at(1));
	QTRY_COMPARE(closed.count(), 1);
	QVERIFY(!channel.isOpen());
}

// What a peer said before it hung up is heard, also if something is sent to it in between.
void TestChannel::lastWords() {
	auto fds = socketPair();
	auto channel = Channel(fds.at(0));
	auto received = QSignalSpy(&channel, &Channel::message);
	auto closed = QSignalSpy(&channel, &Channel::closed);

	Channel::writeBlocking(fds.at(1), {{"t", "first"}});
	Channel::writeBlocking(fds.at(1), {{"t", "last"}});
	close(fds.at(1));
	channel.send({{"t", "too late"}});

	QTRY_COMPARE(closed.count(), 1);
	QCOMPARE(received.count(), 2);
	QCOMPARE(received.at(1).at(0).toJsonObject().value("t").toString(), "last");
}

QTEST_GUILESS_MAIN(TestChannel);
