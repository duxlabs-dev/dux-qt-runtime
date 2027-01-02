#include "netproxy.hpp"
#include <algorithm>
#include <array>
#include <cerrno>
#include <cstring>
#include <utility>

#include <qabstractsocket.h>
#include <qalgorithms.h>
#include <qbytearray.h>
#include <qendian.h>
#include <qhostaddress.h>
#include <qhostinfo.h>
#include <qiodevice.h>
#include <qlist.h>
#include <qlocalsocket.h>
#include <qlogging.h>
#include <qloggingcategory.h>
#include <qminmax.h>
#include <qnamespace.h>
#include <qnetworkinterface.h>
#include <qobject.h>
#include <qpointer.h>
#include <qsocketnotifier.h>
#include <qstring.h>
#include <qtcpsocket.h>
#include <qtimer.h>
#include <qtypes.h>
#include <sys/socket.h>
#include <unistd.h>

#include "../core/logcat.hpp"
#include "compositor.hpp"
#include "sentfiles.hpp"

namespace qs::sandbox {

namespace {
QS_LOGGING_CATEGORY(logProxy, "quickshell.sandbox.proxy", QtWarningMsg);

constexpr int MAX_CONNECTIONS = 32;
// Of these the worker's end opens, and lets others wait. Fewer, as the shell can hear of the end
// of one only after it was asked for the next.
constexpr int AT_ONCE = 24;
// The next ones wait until the minute is over.
constexpr int MAX_CONNECTIONS_PER_MINUTE = 600;
constexpr int MINUTE = 60000;
// Names looked up at once. All of the shell share a few threads for it, which a name that takes
// long holds on to.
constexpr int MAX_LOOKUPS = 4;
constexpr qsizetype MAX_REQUEST = 4096;
constexpr qint64 BUFFER = 256LL * 1024;
constexpr int SETUP_TIMEOUT = 15000;
// How long one address is waited for while there is another.
constexpr int ADDRESS_TIMEOUT = 3000;
// A joined connection that carries nothing for this long is closed.
constexpr int IDLE_TIMEOUT = 300000;
constexpr quint16 HTTPS_PORT = 443;
// The most of the IPv6 internet a home is usually given, as a prefix length.
constexpr int HOME_PREFIX = 56;

bool validHostName(const QString& host) {
	if (host.isEmpty() || host.size() > 253 || !host.contains('.')) return false;
	if (host.startsWith('.') || host.endsWith('.') || host.startsWith('-')) return false;

	auto letters = false;

	for (const auto c: host) {
		const auto ascii = c.unicode();
		const auto letter = ascii >= 'a' && ascii <= 'z';
		letters = letters || letter;
		if (!letter && (ascii < '0' || ascii > '9') && ascii != '-' && ascii != '.') return false;
	}

	// An address written out is not a name. Neither is a name of this machine or its network.
	if (!letters) return false;
	return !(
	    host == "localhost" || host.endsWith(".localhost") || host.endsWith(".local")
	    || host.endsWith(".internal") || host.endsWith(".lan") || host.endsWith(".home.arpa")
	);
}
} // namespace

bool hostAllowed(const QString& host, const QList<QString>& hosts) {
	if (!validHostName(host)) return false;

	return std::ranges::any_of(hosts, [&](const QString& pattern) {
		if (pattern == "*" || pattern == host) return true;
		return pattern.startsWith("*.") && host.endsWith(pattern.sliced(1));
	});
}

bool parseConnect(const QByteArray& request, QString& host, quint16& port) {
	const auto lineEnd = request.indexOf("\r\n");
	if (lineEnd == -1) return false;

	const auto parts = request.left(lineEnd).split(' ');
	if (parts.size() != 3 || parts.at(0) != "CONNECT" || !parts.at(2).startsWith("HTTP/1.")) {
		return false;
	}

	const auto& target = parts.at(1);
	const auto colon = target.lastIndexOf(':');
	if (colon <= 0) return false;

	auto ok = false;
	const auto number = target.sliced(colon + 1).toUInt(&ok);
	if (!ok || number == 0 || number > 65535) return false;

	host = QString::fromLatin1(target.left(colon)).toLower();
	port = static_cast<quint16>(number);
	return true;
}

namespace {
// The IPv4 address that an address of 64:ff9b::/96 stands for, null for another. Networks with
// nothing but IPv6 reach the rest of the internet by these.
QHostAddress translated(const QHostAddress& address) {
	static const auto network = QHostAddress(QStringLiteral("64:ff9b::"));
	if (address.protocol() != QAbstractSocket::IPv6Protocol) return {};
	if (!address.isInSubnet(network, 96)) return {};
	const auto v6 = address.toIPv6Address();
	return QHostAddress(qFromBigEndian<quint32>(v6.c + 12)); // NOLINT
}
} // namespace

bool isPublicAddress(const QHostAddress& address) {
	auto ok = false;
	const auto v4 = address.toIPv4Address(&ok);

	if (!ok) {
		if (address.protocol() != QAbstractSocket::IPv6Protocol) return false;

		const auto v6 = address.toIPv6Address();

		if (const auto inside = translated(address); !inside.isNull()) return isPublicAddress(inside);
		// Only the addresses handed out for the internet at large, 2000::/3. The rest is this
		// machine, its local networks, multicast, and the ranges that carry an IPv4 address
		// that was not looked at: ::/96 and ::ffff:0:0:0/96.
		if ((v6[0] & 0xe0) != 0x20) return false; // NOLINT
		// 2002::/16 carries one as well.
		if (v6[0] == 0x20 && v6[1] == 0x02) return false; // NOLINT
		// Teredo 2001::/32 carries an IPv4 address too; 2001:db8::/32 is for documents.
		if (v6[0] == 0x20 && v6[1] == 0x01 && v6[2] == 0x00 && v6[3] == 0x00) return false; // NOLINT
		if (v6[0] == 0x20 && v6[1] == 0x01 && v6[2] == 0x0d && v6[3] == 0xb8) return false; // NOLINT
		return true;
	}

	const auto inRange = [v4](quint32 base, quint32 bits) {
		return (v4 >> (32 - bits)) == (base >> (32 - bits));
	};

	return !(
	    inRange(0x00000000, 8)     // this network
	    || inRange(0x0a000000, 8)  // private
	    || inRange(0x64400000, 10) // carrier NAT
	    || inRange(0x7f000000, 8)  // loopback
	    || inRange(0xa9fe0000, 16) // link-local
	    || inRange(0xac100000, 12) // private
	    || inRange(0xc0000000, 24) // protocol assignments
	    || inRange(0xc0a80000, 16) // private
	    || inRange(0xc6120000, 15) // benchmarking
	    || inRange(0xe0000000, 3)
	); // multicast and reserved
}

bool isNearbyAddress(const QHostAddress& address, const QList<std::pair<QHostAddress, int>>& own) {
	auto ok = false;
	const auto v4 = address.toIPv4Address(&ok);
	const auto inside = translated(address);
	const auto plain = ok ? QHostAddress(v4) : inside.isNull() ? address : inside;

	return std::ranges::any_of(own, [&](const auto& entry) {
		const auto& [mine, prefix] = entry;
		if (plain.isEqual(mine)) return true;
		auto length = prefix;

		// An address given out one by one has a prefix of its own, and a home that is given
		// several networks has them side by side.
		if (mine.protocol() == QAbstractSocket::IPv6Protocol) {
			length = prefix > 0 ? std::min(prefix, HOME_PREFIX) : HOME_PREFIX;
		}

		return length > 0 && plain.isInSubnet(mine, length);
	});
}

namespace {
QList<std::pair<QHostAddress, int>> ownAddresses() {
	QList<std::pair<QHostAddress, int>> addresses;

	for (const auto& interface: QNetworkInterface::allInterfaces()) {
		for (const auto& entry: interface.addressEntries()) {
			addresses.append({entry.ip(), entry.prefixLength()});
		}
	}

	return addresses;
}
} // namespace

NetProxy::NetProxy(int fd, QList<QString> hosts, QObject* parent)
    : QObject(parent)
    , fd(fd)
    , notifier(new QSocketNotifier(fd, QSocketNotifier::Read, this))
    , mHosts(std::move(hosts)) {
	QObject::connect(this->notifier, &QSocketNotifier::activated, this, &NetProxy::onReadable);
}

NetProxy::~NetProxy() {
	// Each connection counts itself out of the proxy as it goes, so they go first.
	qDeleteAll(this->findChildren<ProxyConnection*>(Qt::FindDirectChildrenOnly));
	close(this->fd);
}

void NetProxy::hangUp() {
	this->notifier->setEnabled(false);
	shutdown(this->fd, SHUT_RDWR);
}

void NetProxy::lookUp(const QString& host, QObject* asker, OnLookedUp then) {
	this->lookups.append({.host = host, .asker = asker, .then = std::move(then)});
	this->lookUpNext();
}

void NetProxy::lookUpNext() {
	while (this->activeLookups < MAX_LOOKUPS && !this->lookups.isEmpty()) {
		const auto next = this->lookups.takeFirst();
		if (!next.asker) continue;
		this->activeLookups++;

		// Not aborted when the asker goes: its thread would be busy with it all the same.
		QHostInfo::lookupHost(next.host, this, [this, next](const QHostInfo& info) {
			this->activeLookups--;
			if (next.asker) next.then(info);
			this->lookUpNext();
		});
	}
}

bool NetProxy::answer(int socket) const {
	char byte = 0;
	iovec io = {.iov_base = &byte, .iov_len = 1}; // NOLINT(misc-include-cleaner)
	std::array<char, CMSG_SPACE(sizeof(int))> control {};

	msghdr message = {};
	message.msg_iov = &io;
	message.msg_iovlen = 1;

	if (socket != -1) {
		message.msg_control = control.data();
		message.msg_controllen = control.size();

		auto* header = CMSG_FIRSTHDR(&message);
		header->cmsg_level = SOL_SOCKET; // NOLINT(misc-include-cleaner)
		header->cmsg_type = SCM_RIGHTS;
		header->cmsg_len = CMSG_LEN(sizeof(int));
		memcpy(CMSG_DATA(header), &socket, sizeof(int)); // NOLINT
	}

	return sendmsg(this->fd, &message, MSG_DONTWAIT | MSG_NOSIGNAL) == 1;
}

void NetProxy::onReadable() {
	// Files that come with the byte are not asked for.
	char byte = 0;
	auto files = false;
	const auto count = receive(this->fd, &byte, 1, files);

	if (count == 0 || (count == -1 && errno != EAGAIN && errno != EINTR)) {
		this->notifier->setEnabled(false);
		return;
	}

	if (count == -1) return;

	if (!this->window.isValid() || this->window.elapsed() >= MINUTE) {
		this->window.start();
		this->windowCount = 0;
		this->windowMessages = 0;
	}

	// Each byte is one wakeup of the shell. A worker that sends far more of them than it may
	// open connections is not opening connections.
	if (++this->windowMessages > MAX_CONNECTIONS_PER_MINUTE * 4) {
		qCWarning(logProxy) << "A worker floods its connection socket, which is closed.";
		this->hangUp();
		return;
	}

	std::array<int, 2> pair = {-1, -1};

	// No more connections than a plugin has use for. One over that is answered with no socket.
	const auto allowed = this->connections < MAX_CONNECTIONS && limits::filesLeft()
	                  && socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0, pair.data()) == 0;

	const auto answered = this->answer(pair.at(1));
	if (pair.at(1) != -1) close(pair.at(1));

	if (!answered) {
		qCWarning(logProxy) << "A worker does not take the connections it asks for.";
		if (pair.at(0) != -1) close(pair.at(0));
		this->hangUp();
		return;
	}

	if (!allowed) return;

	this->connections++;
	new ProxyConnection(pair.at(0), this);
	if (++this->windowCount < MAX_CONNECTIONS_PER_MINUTE) return;

	this->notifier->setEnabled(false);
	const auto left = qMax<qint64>(0, MINUTE - this->window.elapsed());
	QTimer::singleShot(left, this, [this] { this->notifier->setEnabled(true); });
}

ProxyConnection::ProxyConnection(int fd, NetProxy* proxy)
    : QObject(proxy)
    , proxy(proxy)
    , worker(new QLocalSocket(this)) {
	this->worker->setReadBufferSize(BUFFER);

	if (!this->worker->setSocketDescriptor(fd)) {
		close(fd);
		this->deleteLater();
		return;
	}

	QObject::connect(
	    this->worker,
	    &QLocalSocket::readyRead,
	    this,
	    &ProxyConnection::onWorkerReadable
	);
	QObject::connect(this->worker, &QLocalSocket::disconnected, this, [this] {
		this->workerClosed = true;
		this->drain();
	});

	this->deadline.setSingleShot(true);
	QObject::connect(&this->deadline, &QTimer::timeout, this, &ProxyConnection::finish);
	this->deadline.start(SETUP_TIMEOUT);

	this->attempt.setSingleShot(true);
	this->attempt.setInterval(ADDRESS_TIMEOUT);
	QObject::connect(&this->attempt, &QTimer::timeout, this, [this] {
		if (!this->addresses.isEmpty()) this->tryNext();
	});
}

ProxyConnection::~ProxyConnection() { this->proxy->connectionClosed(); }

void ProxyConnection::finish() {
	this->attempt.stop();
	QObject::disconnect(this->worker, nullptr, this, nullptr);
	if (this->remote) QObject::disconnect(this->remote, nullptr, this, nullptr);
	this->deleteLater();
}

// One side has closed. What it sent before that still goes to the other, which is then
// closed in turn.
void ProxyConnection::drain() {
	if (!this->joined || (this->workerClosed && this->remoteClosed)) {
		this->finish();
		return;
	}

	if (this->remoteClosed) {
		this->pump(this->remote, this->worker);
		if (this->remote->bytesAvailable() == 0) this->worker->disconnectFromServer();
	} else {
		this->pump(this->worker, this->remote);
		if (this->worker->bytesAvailable() == 0) this->remote->disconnectFromHost();
	}
}

void ProxyConnection::refuse(const QByteArray& status) {
	this->worker->write("HTTP/1.1 " + status + "\r\nConnection: close\r\n\r\n");
	this->worker->flush();
	this->finish();
}

void ProxyConnection::onWorkerReadable() {
	if (this->joined) {
		this->pump(this->worker, this->remote);
		return;
	}

	// Asked once; what else arrives before the answer waits in the socket.
	if (this->lookingUp || this->remote) return;

	this->request += this->worker->read(MAX_REQUEST - this->request.size());
	const auto end = this->request.indexOf("\r\n\r\n");

	if (end == -1) {
		if (this->request.size() >= MAX_REQUEST) this->refuse("431 Request Header Fields Too Large");
		return;
	}

	QString host;
	quint16 port = 0;

	if (!parseConnect(this->request, host, port)) {
		this->refuse("405 Method Not Allowed");
		return;
	}

	// A client that speaks before it is told to would have that lost here.
	if (end + 4 != this->request.size()) {
		this->refuse("400 Bad Request");
		return;
	}

	if (port != HTTPS_PORT || !hostAllowed(host, this->proxy->hosts())) {
		qCInfo(logProxy) << "Refused a worker's connection to" << host << port;
		this->refuse("403 Forbidden");
		return;
	}

	this->lookingUp = true;
	this->proxy->lookUp(host, this, [this](const QHostInfo& info) { this->onLookedUp(info); });
}

void ProxyConnection::onLookedUp(const QHostInfo& info) {
	// Every address has to be a public one: a name that also points inside is not trusted
	// to be reached at its outside address.
	const auto found = info.addresses();
	const auto own = ownAddresses();
	const auto allPublic = std::ranges::all_of(found, [&](const QHostAddress& address) {
		return isPublicAddress(address) && !isNearbyAddress(address, own);
	});

	if (info.error() != QHostInfo::NoError || found.isEmpty() || !allPublic) {
		this->refuse(found.isEmpty() ? "502 Bad Gateway" : "403 Forbidden");
		return;
	}

	// The addresses that were checked, not the name looked up a second time. The two kinds take
	// turns, as all of one kind can be of no use.
	QList<QHostAddress> first;
	QList<QHostAddress> second;

	for (const auto& address: found) {
		(address.protocol() == found.first().protocol() ? first : second).append(address);
	}

	QList<QHostAddress> mixed;

	for (qsizetype i = 0; i < found.size(); i++) {
		if (i < first.size()) mixed.append(first.at(i));
		if (i < second.size()) mixed.append(second.at(i));
	}

	this->connectTo(mixed, HTTPS_PORT);
}

void ProxyConnection::connectTo(const QList<QHostAddress>& addresses, quint16 port) {
	this->addresses = addresses;
	this->port = port;
	this->tryNext();
}

void ProxyConnection::tryNext() {
	if (this->remote) {
		QObject::disconnect(this->remote, nullptr, this, nullptr);
		this->remote->abort();
		this->remote->deleteLater();
	}

	this->attempt.start();
	this->remote = new QTcpSocket(this);
	this->remote->setReadBufferSize(BUFFER);

	// clang-format off
	QObject::connect(this->remote, &QTcpSocket::connected, this, &ProxyConnection::onRemoteConnected);
	QObject::connect(this->remote, &QTcpSocket::readyRead, this, &ProxyConnection::onRemoteReadable);
	QObject::connect(this->remote, &QTcpSocket::disconnected, this, [this] {
		this->remoteClosed = true;
		this->drain();
	});
	QObject::connect(this->remote, &QTcpSocket::errorOccurred, this, [this](QAbstractSocket::SocketError error) {
		// The far end is done, which drain() sees to once what it sent has been read.
		if (this->joined && error == QAbstractSocket::RemoteHostClosedError) return;
		if (this->joined) this->finish();
		else if (!this->addresses.isEmpty()) this->tryNext();
		else this->refuse("502 Bad Gateway");
	});
	// clang-format on

	this->remote->connectToHost(this->addresses.takeFirst(), this->port);
}

void ProxyConnection::onRemoteConnected() {
	this->joined = true;
	this->attempt.stop();
	this->deadline.start(IDLE_TIMEOUT);
	this->worker->write("HTTP/1.1 200 Connection established\r\n\r\n");

	// Each side is read again once the other has taken what was read before.
	QObject::connect(this->worker, &QLocalSocket::bytesWritten, this, [this] {
		if (this->remoteClosed) this->drain();
		else this->pump(this->remote, this->worker);
	});

	QObject::connect(this->remote, &QTcpSocket::bytesWritten, this, [this] {
		if (this->workerClosed) this->drain();
		else this->pump(this->worker, this->remote);
	});

	this->pump(this->worker, this->remote);
}

void ProxyConnection::onRemoteReadable() {
	if (this->joined) this->pump(this->remote, this->worker);
}

void ProxyConnection::pump(QIODevice* from, QIODevice* to) {
	while (from->bytesAvailable() > 0 && to->bytesToWrite() < BUFFER) {
		const auto data = from->read(BUFFER - to->bytesToWrite());
		if (data.isEmpty()) break;
		to->write(data);
		this->deadline.start(IDLE_TIMEOUT);
	}
}

NetRelay::NetRelay(int listenFd, int proxyFd, QObject* parent)
    : QObject(parent)
    , proxyFd(proxyFd)
    , notifier(new QSocketNotifier(proxyFd, QSocketNotifier::Read, this)) {
	if (!this->server.setSocketDescriptor(listenFd)) {
		qCWarning(logProxy) << "Could not listen for the worker's own connections.";
		return;
	}

	QObject::connect(&this->server, &QTcpServer::newConnection, this, &NetRelay::onNewConnection);
	QObject::connect(this->notifier, &QSocketNotifier::activated, this, &NetRelay::onAnswer);
}

void NetRelay::onNewConnection() {
	// The others wait with the server until one of these is done.
	while (this->open < AT_ONCE) {
		auto* client = this->server.nextPendingConnection();
		if (!client) return;

		// Gone while it waited. Nothing would tell of its end any more.
		if (client->state() != QAbstractSocket::ConnectedState) {
			client->deleteLater();
			continue;
		}

		this->open++;

		QObject::connect(
		    client,
		    &QObject::destroyed,
		    this,
		    [this] {
			    this->open--;
			    this->onNewConnection();
		    },
		    Qt::QueuedConnection
		);

		const char byte = 0;

		if (send(this->proxyFd, &byte, 1, MSG_NOSIGNAL) != 1) {
			client->deleteLater();
			continue;
		}

		client->setReadBufferSize(BUFFER);
		QObject::connect(client, &QTcpSocket::disconnected, client, &QObject::deleteLater);
		this->waiting.append(client);
	}
}

void NetRelay::onAnswer() {
	char byte = 0;
	iovec io = {.iov_base = &byte, .iov_len = 1};
	std::array<char, CMSG_SPACE(sizeof(int))> control {};

	msghdr message = {};
	message.msg_iov = &io;
	message.msg_iovlen = 1;
	message.msg_control = control.data();
	message.msg_controllen = control.size();

	const auto count = recvmsg(this->proxyFd, &message, MSG_DONTWAIT | MSG_CMSG_CLOEXEC);
	if (count == -1 && (errno == EAGAIN || errno == EINTR)) return;

	// The shell answers no more.
	if (count <= 0) {
		this->notifier->setEnabled(false);

		for (const auto& client: std::exchange(this->waiting, {})) {
			if (client) client->deleteLater();
		}

		return;
	}

	auto fd = -1;
	const auto* header = CMSG_FIRSTHDR(&message);

	if (header && header->cmsg_level == SOL_SOCKET && header->cmsg_type == SCM_RIGHTS) {
		memcpy(&fd, CMSG_DATA(header), sizeof(int)); // NOLINT
	}

	const auto client = this->waiting.isEmpty() ? nullptr : this->waiting.takeFirst();

	if (client && fd != -1) {
		NetRelay::join(client, fd);
		return;
	}

	if (fd != -1) close(fd);
	if (client) client->deleteLater();
}

void NetRelay::join(QTcpSocket* client, int fd) {
	auto* shell = new QLocalSocket(client);

	if (!shell->setSocketDescriptor(fd)) {
		close(fd);
		client->deleteLater();
		return;
	}

	shell->setReadBufferSize(BUFFER);

	const auto pump = [](QIODevice* from, QIODevice* to) {
		while (from->bytesAvailable() > 0 && to->bytesToWrite() < BUFFER) {
			const auto data = from->read(BUFFER - to->bytesToWrite());
			if (data.isEmpty()) break;
			to->write(data);
		}
	};

	// clang-format off
	QObject::connect(client, &QTcpSocket::readyRead, shell, [=] { pump(client, shell); });
	QObject::connect(shell, &QLocalSocket::bytesWritten, client, [=] { pump(client, shell); });
	QObject::connect(shell, &QLocalSocket::readyRead, client, [=] { pump(shell, client); });
	QObject::connect(client, &QTcpSocket::bytesWritten, shell, [=] { pump(shell, client); });
	QObject::connect(shell, &QLocalSocket::disconnected, client, [=] {
		// What the far end sent before it closed still has to reach the worker's client.
		pump(shell, client);
		client->disconnectFromHost();
	});
	// clang-format on

	pump(client, shell);
}

} // namespace qs::sandbox
