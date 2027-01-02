#include "hostfile.hpp"

#include <qbytearray.h>
#include <qdir.h>
#include <qfile.h>
#include <qfileinfo.h>
#include <qstring.h>
#include <qtemporarydir.h>
#include <qtest.h>
#include <qtestcase.h>
#include <qtestdata.h>
#include <qtestsupport_core.h>

#include "../hostfile.hpp"

using qs::sandbox::HostFile;

namespace {
QByteArray read(const QString& path) {
	QFile file(path);
	return file.open(QFile::ReadOnly) ? file.readAll() : QByteArray();
}

void write(const QString& path, const QByteArray& text) {
	QFile file(path);
	QVERIFY(file.open(QFile::WriteOnly) && file.write(text) == text.size());
}

// As most programs do it: another file takes its place.
void replace(const QString& path, const QByteArray& text) {
	write(path + ".new", text);
	QFile::remove(path);
	QVERIFY(QFile::rename(path + ".new", path));
}
} // namespace

void TestHostFile::nameServers_data() {
	QTest::addColumn<bool>("isThere");
	QTest::newRow("written before") << true;
	// The shell can start before what writes the file.
	QTest::newRow("written later") << false;
}

void TestHostFile::nameServers() {
	QFETCH(const bool, isThere);
	const QTemporaryDir base;
	const auto run = base.filePath("run");
	const auto etc = base.filePath("etc/resolv.conf");
	QVERIFY(QDir(base.path()).mkdir("etc"));
	QVERIFY(QFile::link("../run/resolv.conf", etc));
	if (isThere) QVERIFY(QDir().mkdir(run));

	const HostFile file(etc, base.filePath("copy"), HostFile::Kind::Text);
	const auto copy = base.filePath("copy/resolv.conf");
	if (!isThere) QVERIFY(QDir().mkdir(run));

	replace(run + "/resolv.conf", "nameserver 192.0.2.1\n");
	QTRY_COMPARE(read(copy), "nameserver 192.0.2.1\n");
	replace(run + "/resolv.conf", "nameserver 192.0.2.2\n");
	QTRY_COMPARE(read(copy), "nameserver 192.0.2.2\n");
	write(run + "/resolv.conf", "nameserver 192.0.2.3\n");
	QTRY_COMPARE(read(copy), "nameserver 192.0.2.3\n");

	// The service that writes it starts again.
	QVERIFY(QDir(run).removeRecursively() && QDir().mkdir(run));
	replace(run + "/resolv.conf", "nameserver 192.0.2.4\n");
	QTRY_COMPARE(read(copy), "nameserver 192.0.2.4\n");

	// No link any more, and then gone: the last ones stay.
	replace(etc, "nameserver 192.0.2.5\n");
	QTRY_COMPARE(read(copy), "nameserver 192.0.2.5\n");
	QVERIFY(QFile::remove(etc));
	QTest::qWait(50);
	QCOMPARE(read(copy), "nameserver 192.0.2.5\n");
}

void TestHostFile::timeZone() {
	const QTemporaryDir base;
	const auto zones = base.filePath("zoneinfo");
	const auto etc = base.filePath("etc/localtime");
	QVERIFY(QDir(base.path()).mkdir("etc") && QDir().mkdir(zones));
	for (const auto* name: {"Paris", "Tokyo"}) write(zones + '/' + name, name);
	QVERIFY(QFile::link("../zoneinfo/Paris", etc));

	const HostFile file(etc, base.filePath("copy"), HostFile::Kind::Link);
	const auto copy = base.filePath("copy/localtime");
	QCOMPARE(QFileInfo(copy).symLinkTarget(), zones + "/Paris");

	QVERIFY(QFile::remove(etc) && QFile::link("../zoneinfo/Tokyo", etc));
	QTRY_COMPARE(QFileInfo(copy).symLinkTarget(), zones + "/Tokyo");

	// UTC.
	QVERIFY(QFile::remove(etc));
	QTRY_VERIFY(!QFileInfo(copy).isSymLink());

	replace(etc, "rules");
	QTRY_COMPARE(read(copy), "rules");
	QVERIFY(QFile::remove(etc) && QFile::link("../zoneinfo/Paris", etc));
	QTRY_COMPARE(QFileInfo(copy).symLinkTarget(), zones + "/Paris");
	QCOMPARE(read(zones + "/Paris"), "Paris");
}

// As a service with a directory for each version of its files does it.
void TestHostFile::linkOnTheWay() {
	const QTemporaryDir base;
	const auto etc = base.filePath("etc/resolv.conf");
	const auto current = base.filePath("run/current");
	QVERIFY(QDir(base.path()).mkdir("etc"));
	for (const auto* name: {"1", "2"}) {
		QVERIFY(QDir(base.path()).mkpath(QString("run/%1").arg(name)));
		write(base.filePath(QString("run/%1/resolv.conf").arg(name)), name);
	}

	QVERIFY(QFile::link("1", current));
	QVERIFY(QFile::link("../run/current/resolv.conf", etc));
	const HostFile file(etc, base.filePath("copy"), HostFile::Kind::Text);
	QCOMPARE(read(base.filePath("copy/resolv.conf")), "1");

	QVERIFY(QFile::remove(current) && QFile::link("2", current));
	QTRY_COMPARE(read(base.filePath("copy/resolv.conf")), "2");
}

// A worker that can write beside it could have put one there.
void TestHostFile::directoryIsLink() {
	const QTemporaryDir base;
	write(base.filePath("resolv.conf"), "nameserver 192.0.2.1\n");
	QVERIFY(QDir(base.path()).mkdir("elsewhere"));
	QVERIFY(QFile::link("elsewhere", base.filePath("copy")));
	HostFile file(base.filePath("resolv.conf"), base.filePath("copy"), HostFile::Kind::Text);
	QVERIFY(!file.update());
	QVERIFY(QDir(base.filePath("elsewhere")).isEmpty());
}

QTEST_MAIN(TestHostFile);
