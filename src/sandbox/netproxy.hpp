#pragma once

#include <functional>
#include <utility>

#include <qbytearray.h>
#include <qelapsedtimer.h>
#include <qhostaddress.h>
#include <qhostinfo.h>
#include <qlist.h>
#include <qlocalsocket.h>
#include <qobject.h>
#include <qpointer.h>
#include <qsocketnotifier.h>
#include <qstring.h>
#include <qtclasshelpermacros.h>
#include <qtcpserver.h>
#include <qtcpsocket.h>
#include <qtimer.h>
#include <qtmetamacros.h>
#include <qtypes.h>

namespace qs::sandbox {

// How a worker without a network reaches the hosts it was given. The worker's HTTP stack
// talks to a proxy on its own loopback, which is NetRelay. For each connection NetRelay asks
// the shell for a socket, with one byte. The shell's NetProxy makes a pair, keeps one end and
// answers with the other. It reads the CONNECT request off its own end, and only joins it to
// the host it names if that host is on the list.
//
// The shell never takes a socket from the worker: whoever has a copy of it can make it a
// blocking one, and the shell would wait in a write for a worker that does not read.
//
// The worker never gets a socket that can reach anything but that loopback port, and the
// shell never sees what goes through a connection it has joined: that is TLS between the
// worker and the far end.

// True if the name is one of the hosts, `*.example.com` covering every name under it and
// `*` every name.
[[nodiscard]] bool hostAllowed(const QString& host, const QList<QString>& hosts);
// The host and port a CONNECT request names. False for anything else.
[[nodiscard]] bool parseConnect(const QByteArray& request, QString& host, quint16& port);
// True for an address on the internet at large: not this machine, not its local networks.
[[nodiscard]] bool isPublicAddress(const QHostAddress& address);
// True for an address of this machine or of a network it is on, given its own addresses with
// their prefix lengths. With IPv6 the devices of a home have addresses of the internet's.
[[nodiscard]] bool
isNearbyAddress(const QHostAddress& address, const QList<std::pair<QHostAddress, int>>& own);

// The shell's end.
class NetProxy: public QObject {
	Q_OBJECT;

public:
	// Takes ownership of fd, the shell's end of the pair the worker asks for connections over.
	explicit NetProxy(int fd, QList<QString> hosts, QObject* parent);
	~NetProxy() override;
	Q_DISABLE_COPY_MOVE(NetProxy);

	[[nodiscard]] const QList<QString>& hosts() const { return this->mHosts; }
	void connectionClosed() { this->connections--; }

	using OnLookedUp = std::function<void(const QHostInfo&)>;
	// Looks up a name, after the others that were asked for. Nothing comes of it once `asker` is
	// gone.
	void lookUp(const QString& host, QObject* asker, OnLookedUp then);

private slots:
	void onReadable();

private:
	// Answers a request, without a socket for -1. False if the worker does not take it.
	[[nodiscard]] bool answer(int socket) const;
	void hangUp();
	void lookUpNext();

	struct Lookup {
		QString host;
		QPointer<QObject> asker;
		OnLookedUp then;
	};

	int fd;
	QSocketNotifier* notifier;
	QList<QString> mHosts;
	int connections = 0;
	QElapsedTimer window;
	int windowCount = 0;
	int windowMessages = 0;
	QList<Lookup> lookups;
	// Under way, also those that nobody waits for any more.
	int activeLookups = 0;
};

// One connection of a worker, from its CONNECT request to the end.
class ProxyConnection: public QObject {
	Q_OBJECT;

public:
	explicit ProxyConnection(int fd, NetProxy* proxy);
	~ProxyConnection() override;
	Q_DISABLE_COPY_MOVE(ProxyConnection);

	// Joins the worker to what is at the first of these addresses to answer. They were checked.
	void connectTo(const QList<QHostAddress>& addresses, quint16 port);

private slots:
	void onWorkerReadable();
	void onLookedUp(const QHostInfo& info);
	void tryNext();
	void onRemoteConnected();
	void onRemoteReadable();
	void finish();

private:
	void refuse(const QByteArray& status);
	void pump(QIODevice* from, QIODevice* to);
	void drain();

	NetProxy* proxy;
	QLocalSocket* worker;
	QTcpSocket* remote = nullptr;
	QByteArray request;
	// The ones to try if the one before is of no use.
	QList<QHostAddress> addresses;
	quint16 port = 0;
	QTimer deadline;
	QTimer attempt;
	bool lookingUp = false;
	bool joined = false;
	bool workerClosed = false;
	bool remoteClosed = false;
};

// The worker's end: a listener on the worker's own loopback, and a pipe for each connection
// between that and the shell.
class NetRelay: public QObject {
	Q_OBJECT;

public:
	// listenFd is bound and listening; proxyFd is the worker's end of the pair to the shell.
	explicit NetRelay(int listenFd, int proxyFd, QObject* parent);

private slots:
	void onNewConnection();
	void onAnswer();

private:
	static void join(QTcpSocket* client, int fd);

	QTcpServer server;
	int open = 0;
	int proxyFd;
	QSocketNotifier* notifier;
	// The ones that wait for the shell's answer, in the order it was asked. Null once gone.
	QList<QPointer<QTcpSocket>> waiting;
};

} // namespace qs::sandbox
