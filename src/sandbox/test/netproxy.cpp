#include "netproxy.hpp"
#include <array>
#include <cerrno>
#include <cstring>
#include <utility>

#include <fcntl.h>
#include <netinet/in.h>
#include <qabstractsocket.h>
#include <qbytearray.h>
#include <qhostaddress.h>
#include <qhostinfo.h>
#include <qlist.h>
#include <qlocalsocket.h>
#include <qlogging.h>
#include <qobject.h>
#include <qscopeguard.h>
#include <qstring.h>
#include <qtcpserver.h>
#include <qtcpsocket.h>
#include <qtest.h>
#include <qtestcase.h>
#include <qtestsupport_core.h>
#include <qtypes.h>
#include <sys/socket.h>
#include <sys/types.h>
#include <unistd.h>

#include "../netproxy.hpp"

using namespace qs::sandbox;

void TestNetProxy::hosts() {
	const QList<QString> listed = {"api.example.com", "*.cdn.example.com"};

	QVERIFY(hostAllowed("api.example.com", listed));
	QVERIFY(hostAllowed("a.cdn.example.com", listed));
	QVERIFY(hostAllowed("a.b.cdn.example.com", listed));

	// Not the parent, not look-alikes.
	QVERIFY(!hostAllowed("cdn.example.com", listed));
	QVERIFY(!hostAllowed("evilcdn.example.com", listed));
	QVERIFY(!hostAllowed("example.com", listed));
	QVERIFY(!hostAllowed("api.example.com.evil.net", listed));
	QVERIFY(!hostAllowed("", listed));

	// Any name, but no address and no local name.
	const QList<QString> every = {"*"};
	QVERIFY(hostAllowed("anything.example.net", every));
	QVERIFY(!hostAllowed("127.0.0.1", every));
	QVERIFY(!hostAllowed("192.168.1.1", every));
	QVERIFY(!hostAllowed("localhost", every));
	QVERIFY(!hostAllowed("printer.local", every));
	QVERIFY(!hostAllowed("router.lan", every));
	QVERIFY(!hostAllowed("nodots", every));
	QVERIFY(!hostAllowed("[::1]", every));
	QVERIFY(!hostAllowed("exa mple.com", every));
	QVERIFY(!hostAllowed("example.com.", every));
}

void TestNetProxy::connectRequests() {
	QString host;
	quint16 port = 0;

	QVERIFY(parseConnect("CONNECT Api.Example.com:443 HTTP/1.1\r\nHost: x\r\n\r\n", host, port));
	QCOMPARE(host, "api.example.com");
	QCOMPARE(port, 443);

	QVERIFY(parseConnect("CONNECT example.com:8443 HTTP/1.0\r\n\r\n", host, port));
	QCOMPARE(port, 8443);

	// Anything but CONNECT would have the shell make the request itself.
	QVERIFY(!parseConnect("GET http://example.com/ HTTP/1.1\r\n\r\n", host, port));
	QVERIFY(!parseConnect("CONNECT example.com HTTP/1.1\r\n\r\n", host, port));
	QVERIFY(!parseConnect("CONNECT example.com:0 HTTP/1.1\r\n\r\n", host, port));
	QVERIFY(!parseConnect("CONNECT example.com:70000 HTTP/1.1\r\n\r\n", host, port));
	QVERIFY(!parseConnect("CONNECT example.com:443 SPDY/3\r\n\r\n", host, port));
	QVERIFY(!parseConnect("CONNECT example.com:443 HTTP/1.1", host, port));
	QVERIFY(!parseConnect("CONNECT  example.com:443 HTTP/1.1\r\n\r\n", host, port));
}

void TestNetProxy::addresses() {
	for (const auto* address:
	     {"93.184.216.34",
	      "8.8.8.8",
	      "2606:2800:220:1:248:1893:25c8:1946",
	      // An IPv4 address, as a network with nothing but IPv6 has it.
	      "64:ff9b::5db8:d822"})
	{
		QVERIFY2(isPublicAddress(QHostAddress(address)), address);
	}

	for (const auto* address:
	     {
	         "127.0.0.1",
	         "127.8.9.1",
	         "10.0.0.1",
	         "172.16.0.1",
	         "172.31.255.255",
	         "192.168.1.1",
	         "169.254.169.254",
	         "100.64.0.1",
	         "0.0.0.0",
	         "224.0.0.1",
	         "255.255.255.255",
	         "::1",
	         "::",
	         "fe80::1",
	         "fc00::1",
	         "fd12:3456::1",
	         "ff02::1",
	         "::ffff:127.0.0.1",
	         "::ffff:192.168.1.1",
	         "::127.0.0.1",
	         "::ffff:0:127.0.0.1",
	         "100::1",
	         "4000::1",
	         "64:ff9b::7f00:1",
	         "64:ff9b::c0a8:101",
	         "64:ff9b:1::5db8:d822",
	         "2002:7f00:1::1",
	         "fec0::1",
	         "2001:0:4136:e378:8000:63bf:3fff:fdd2",
	         "2001:db8::1",
	     })
	{
		QVERIFY2(!isPublicAddress(QHostAddress(address)), address);
	}

	// Next to the private ranges, not in them.
	QVERIFY(isPublicAddress(QHostAddress("172.32.0.1")));
	QVERIFY(isPublicAddress(QHostAddress("100.128.0.1")));
}

// With IPv6 a printer at home has an address on the internet.
void TestNetProxy::nearbyAddresses() {
	const QList<std::pair<QHostAddress, int>> own = {
	    {QHostAddress("2a02:8108:1:2200::10"), 64},
	    // From DHCP, which says nothing of the network.
	    {QHostAddress("2a02:8108:7:100::5"), 128},
	    {QHostAddress("203.0.113.20"), 28},
	};

	for (const auto* address:
	     {
	         "2a02:8108:1:2200::10",
	         "2a02:8108:1:2200::99",
	         "2a02:8108:1:22ff::1", // another network of the same home
	         "2a02:8108:7:100::1",
	         "203.0.113.17",
	         "::ffff:203.0.113.17",
	         "64:ff9b::cb00:7111",
	     })
	{
		QVERIFY2(isNearbyAddress(QHostAddress(address), own), address);
	}

	for (const auto* address: {"2a02:8108:1:2300::1", "2606:2800:220:1::1", "203.0.113.40"}) {
		QVERIFY2(!isNearbyAddress(QHostAddress(address), own), address);
	}
}

namespace {
struct Answer {
	bool answered = false;
	int fd = -1;
};

// Reads the proxy's answer to one request.
Answer nextAnswer(int proxyFd) {
	char byte = 0;
	iovec io = {.iov_base = &byte, .iov_len = 1}; // NOLINT(misc-include-cleaner)
	std::array<char, CMSG_SPACE(sizeof(int))> control {};

	msghdr message = {};
	message.msg_iov = &io;
	message.msg_iovlen = 1;
	message.msg_control = control.data();
	message.msg_controllen = control.size();

	ssize_t count = -1;
	(void) QTest::qWaitFor(
	    [&] {
		    count = recvmsg(proxyFd, &message, MSG_DONTWAIT);
		    return count != -1;
	    },
	    1000
	);

	Answer answer;
	answer.answered = count == 1;

	const auto* header = CMSG_FIRSTHDR(&message);
	if (answer.answered && header && header->cmsg_type == SCM_RIGHTS) {
		memcpy(&answer.fd, CMSG_DATA(header), sizeof(int)); // NOLINT
	}

	return answer;
}

void ask(int proxyFd) { QCOMPARE(write(proxyFd, "", 1), 1); }

// Everything up to the end of the connection.
QByteArray readAll(int fd) {
	QByteArray data;

	(void) QTest::qWaitFor(
	    [&] {
		    std::array<char, 65536> chunk {};
		    const auto count = recv(fd, chunk.data(), chunk.size(), MSG_DONTWAIT);
		    if (count > 0) data.append(chunk.data(), count);
		    return count == 0;
	    },
	    5000
	);

	return data;
}
} // namespace

// A socket from the worker could make the shell block, so the proxy answers with its own.
void TestNetProxy::workerSocketIgnored() {
	std::array<int, 2> control {};
	QCOMPARE(socketpair(AF_UNIX, SOCK_STREAM, 0, control.data()), 0);
	auto proxy = NetProxy(control.at(0), {"example.com"}, nullptr);

	std::array<int, 2> own {};
	QCOMPARE(socketpair(AF_UNIX, SOCK_STREAM, 0, own.data()), 0);

	char byte = 0;
	iovec io = {.iov_base = &byte, .iov_len = 1};
	std::array<char, CMSG_SPACE(sizeof(int))> buffer {};
	msghdr message = {};
	message.msg_iov = &io;
	message.msg_iovlen = 1;
	message.msg_control = buffer.data();
	message.msg_controllen = buffer.size();
	auto* header = CMSG_FIRSTHDR(&message);
	header->cmsg_level = SOL_SOCKET; // NOLINT(misc-include-cleaner)
	header->cmsg_type = SCM_RIGHTS;
	header->cmsg_len = CMSG_LEN(sizeof(int));
	memcpy(CMSG_DATA(header), &own.at(1), sizeof(int)); // NOLINT
	QCOMPARE(sendmsg(control.at(1), &message, 0), 1);
	close(own.at(1));

	const auto answer = nextAnswer(control.at(1));
	QVERIFY(answer.answered);
	QVERIFY(answer.fd != -1);

	QTRY_COMPARE(recv(own.at(0), &byte, 1, MSG_DONTWAIT), 0);
	close(own.at(0));

	// O_NONBLOCK belongs to one end only.
	const auto sockets = proxy.findChildren<QLocalSocket*>();
	QCOMPARE(sockets.size(), 1);
	const auto shellFd = static_cast<int>(sockets.first()->socketDescriptor());
	QCOMPARE(fcntl(answer.fd, F_SETFL, 0), 0);
	const auto flags = fcntl(shellFd, F_GETFL);
	QVERIFY(flags != -1 && (flags & O_NONBLOCK) != 0); // NOLINT(hicpp-signed-bitwise)

	close(answer.fd);
	close(control.at(1));
}

void TestNetProxy::refusals_data() {
	QTest::addColumn<QByteArray>("request");
	QTest::addColumn<QByteArray>("status");

	const QByteArray connect = "CONNECT listed.invalid:443 HTTP/1.1\r\n";
	QTest::newRow("method") << QByteArray("GET / HTTP/1.1\r\n\r\n") << QByteArray("405");
	QTest::newRow("host") << QByteArray("CONNECT other.invalid:443 HTTP/1.1\r\n\r\n")
	                      << QByteArray("403");
	QTest::newRow("port") << QByteArray("CONNECT listed.invalid:8443 HTTP/1.1\r\n\r\n")
	                      << QByteArray("403");
	QTest::newRow("early data") << connect + "\r\nhello" << QByteArray("400");
	QTest::newRow("long header") << connect + "X: " + QByteArray(4096, 'x') << QByteArray("431");
}

void TestNetProxy::refusals() {
	QFETCH(const QByteArray, request);
	QFETCH(const QByteArray, status);
	std::array<int, 2> control {};
	QCOMPARE(socketpair(AF_UNIX, SOCK_STREAM, 0, control.data()), 0);
	const auto proxy = NetProxy(control.at(0), {"listed.invalid"}, nullptr);

	ask(control.at(1));
	const auto fd = nextAnswer(control.at(1)).fd;
	QVERIFY(fd != -1);
	QCOMPARE(write(fd, request.constData(), static_cast<size_t>(request.size())), request.size());
	const auto answer = readAll(fd);
	QVERIFY2(answer.startsWith("HTTP/1.1 " + status + ' '), answer.constData());

	close(fd);
	close(control.at(1));
}

void TestNetProxy::connectionLimits() {
	std::array<int, 2> control {};
	QCOMPARE(socketpair(AF_UNIX, SOCK_STREAM, 0, control.data()), 0);
	auto proxy = NetProxy(control.at(0), {"example.com"}, nullptr);
	QList<int> open;

	// Over the limit the answer has no socket.
	for (auto i = 0; i < 40; i++) {
		ask(control.at(1));
		const auto answer = nextAnswer(control.at(1));
		QVERIFY(answer.answered);
		QCOMPARE(answer.fd != -1, i < 32);
		if (answer.fd != -1) open.append(answer.fd);
	}

	close(open.takeLast());
	QTRY_COMPARE(proxy.findChildren<QLocalSocket*>().size(), 31);
	ask(control.at(1));
	open.append(nextAnswer(control.at(1)).fd);
	QVERIFY(open.last() != -1);
	for (const auto fd: open) close(fd);

	const auto flood = QByteArray(2000, 0);
	QCOMPARE(
	    write(control.at(1), flood.constData(), static_cast<size_t>(flood.size())),
	    flood.size()
	);
	// Reading none of the answers ends it.
	QTRY_VERIFY(send(control.at(1), "", 1, MSG_NOSIGNAL | MSG_DONTWAIT) == -1 && errno == EPIPE);
	close(control.at(1));
}

// The next ones wait for the minute to end, and the worker is not hung up on.
void TestNetProxy::connectionsPerMinute() {
	std::array<int, 2> control {};
	QCOMPARE(socketpair(AF_UNIX, SOCK_STREAM, 0, control.data()), 0);
	auto proxy = NetProxy(control.at(0), {"example.com"}, nullptr);

	for (auto i = 0; i < 30; i++) {
		for (auto j = 0; j < 20; j++) ask(control.at(1));

		for (auto j = 0; j < 20; j++) {
			const auto fd = nextAnswer(control.at(1)).fd;
			QVERIFY(fd != -1);
			close(fd);
		}

		QTRY_COMPARE(proxy.findChildren<QLocalSocket*>().size(), 0);
	}

	ask(control.at(1));
	QVERIFY(!nextAnswer(control.at(1)).answered);
	QCOMPARE(send(control.at(1), "", 1, MSG_NOSIGNAL), 1);
	close(control.at(1));
}

// More than are looked up at once. All have their turn, but for one nobody waits for any more.
void TestNetProxy::lookups() {
	std::array<int, 2> control {};
	QCOMPARE(socketpair(AF_UNIX, SOCK_STREAM, 0, control.data()), 0);
	auto proxy = NetProxy(control.at(0), {}, nullptr);
	auto found = 0;
	auto gone = false;

	{
		QObject asker;
		for (auto i = 0; i < 5; i++) {
			proxy.lookUp("localhost", &asker, [&](const QHostInfo&) { gone = true; });
		}
	}

	for (auto i = 0; i < 10; i++) {
		proxy.lookUp("localhost", &proxy, [&](const QHostInfo&) { found++; });
	}

	QTRY_COMPARE(found, 10);
	QVERIFY(!gone);
	close(control.at(1));
}

namespace {
// Listens on this machine, on a port of its own.
int listenHere(quint16& port) {
	const auto listener = socket(AF_INET, SOCK_STREAM, 0);
	sockaddr_in address = {};
	address.sin_family = AF_INET;
	address.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
	socklen_t size = sizeof(address);
	// NOLINTBEGIN(cppcoreguidelines-pro-type-reinterpret-cast)
	const auto listens = bind(listener, reinterpret_cast<sockaddr*>(&address), size) == 0
	                  && listen(listener, 64) == 0
	                  && getsockname(listener, reinterpret_cast<sockaddr*>(&address), &size) == 0;
	// NOLINTEND(cppcoreguidelines-pro-type-reinterpret-cast)
	if (!listens) qFatal("could not listen");
	port = ntohs(address.sin_port);
	return listener;
}
} // namespace

void TestNetProxy::relay() {
	std::array<int, 2> control {};
	QCOMPARE(socketpair(AF_UNIX, SOCK_STREAM, 0, control.data()), 0);
	auto proxy = NetProxy(control.at(0), {"example.com"}, nullptr);

	quint16 port = 0;
	const auto listener = listenHere(port);

	const auto closeControl = qScopeGuard([&] { close(control.at(1)); });
	auto relay = NetRelay(listener, control.at(1), nullptr);
	// More than it opens at once: the others wait for their turn.
	std::array<QTcpSocket, 60> clients;

	for (auto& client: clients) {
		client.connectToHost(QHostAddress::LocalHost, port);
	}

	for (auto& client: clients) QTRY_COMPARE(client.state(), QAbstractSocket::ConnectedState);
	QTRY_COMPARE(proxy.findChildren<QLocalSocket*>().size(), 24);

	for (auto& client: clients) {
		client.write("CONNECT other.example.org:443 HTTP/1.1\r\n\r\n");
	}

	for (auto& client: clients) {
		QTRY_VERIFY(client.bytesAvailable() > 0);
		QVERIFY(client.readAll().startsWith("HTTP/1.1 403 "));
		QTRY_COMPARE(client.state(), QAbstractSocket::UnconnectedState);
	}
}

// Those that give up while they wait for a turn take none.
void TestNetProxy::goneBeforeTheirTurn() {
	std::array<int, 2> control {};
	QCOMPARE(socketpair(AF_UNIX, SOCK_STREAM, 0, control.data()), 0);
	auto proxy = NetProxy(control.at(0), {"example.com"}, nullptr);
	const auto closeControl = qScopeGuard([&] { close(control.at(1)); });
	quint16 port = 0;
	const auto listener = listenHere(port);
	auto relay = NetRelay(listener, control.at(1), nullptr);
	const auto opened = [&] { return proxy.findChildren<QLocalSocket*>().size(); };

	std::array<QTcpSocket, 24> busy;
	for (auto& client: busy) client.connectToHost(QHostAddress::LocalHost, port);
	QTRY_COMPARE(opened(), 24);

	{
		std::array<QTcpSocket, 24> gone;
		for (auto& client: gone) client.connectToHost(QHostAddress::LocalHost, port);
		for (auto& client: gone) QTRY_COMPARE(client.state(), QAbstractSocket::ConnectedState);
		// For the relay to have them waiting before they leave, and to hear of that.
		QTest::qWait(100);
		for (auto& client: gone) client.abort();
		QTest::qWait(100);
	}

	for (auto& client: busy) client.abort();
	QTRY_COMPARE(opened(), 0);

	QTcpSocket next;
	next.connectToHost(QHostAddress::LocalHost, port);
	next.write("CONNECT other.example.org:443 HTTP/1.1\r\n\r\n");
	QTRY_VERIFY(next.bytesAvailable() > 0);
	QVERIFY(next.readAll().startsWith("HTTP/1.1 403 "));
}

// One address of a name can be of no use, such as its IPv6 one on a network without.
void TestNetProxy::nextAddress() {
	QTcpServer server;
	QVERIFY(server.listen(QHostAddress::LocalHost));
	std::array<int, 2> control {};
	QCOMPARE(socketpair(AF_UNIX, SOCK_STREAM, 0, control.data()), 0);
	auto proxy = NetProxy(control.at(0), {}, nullptr);

	const auto connect = [&](const QList<QHostAddress>& addresses) {
		std::array<int, 2> pair {};
		if (socketpair(AF_UNIX, SOCK_STREAM, 0, pair.data()) != 0) return QByteArray();
		auto* connection = new ProxyConnection(pair.at(0), &proxy);
		connection->connectTo(addresses, server.serverPort());
		if (QTest::qWaitFor([&] { return server.hasPendingConnections(); }, 500)) {
			server.nextPendingConnection()->disconnectFromHost();
		}
		const auto answer = readAll(pair.at(1));
		close(pair.at(1));
		return answer;
	};

	// Nothing listens on this one.
	const auto other = QHostAddress("127.0.0.2");
	const auto answer = connect({other, QHostAddress(QHostAddress::LocalHost)});
	QVERIFY2(answer.startsWith("HTTP/1.1 200 "), answer.constData());
	QVERIFY(connect({other, other}).startsWith("HTTP/1.1 502 "));
	close(control.at(1));
}

// A server may close as soon as it has sent its answer, long before a slow worker has read it.
void TestNetProxy::farEndCloses() {
	QTcpServer server;
	QVERIFY(server.listen(QHostAddress::LocalHost));
	const auto body = QByteArray(3LL * 1024 * 1024, 'x');

	QObject::connect(&server, &QTcpServer::newConnection, &server, [&] {
		auto* client = server.nextPendingConnection();
		client->write(body);
		client->disconnectFromHost();
	});

	std::array<int, 2> control {};
	QCOMPARE(socketpair(AF_UNIX, SOCK_STREAM, 0, control.data()), 0);
	auto proxy = NetProxy(control.at(0), {}, nullptr);
	std::array<int, 2> pair {};
	QCOMPARE(socketpair(AF_UNIX, SOCK_STREAM, 0, pair.data()), 0);
	auto* connection = new ProxyConnection(pair.at(0), &proxy);
	connection->connectTo({QHostAddress(QHostAddress::LocalHost)}, server.serverPort());

	const auto answer = readAll(pair.at(1));
	QCOMPARE(answer.size() - answer.indexOf("\r\n\r\n") - 4, body.size());
	close(pair.at(1));
	close(control.at(1));
}

QTEST_GUILESS_MAIN(TestNetProxy);
