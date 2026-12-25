#include "toolsupport.hpp"
#include <cstdio>
#include <cstring>

#include <qcoreapplication.h>
#include <qdir.h>
#include <qfile.h>
#include <qfileinfo.h>
#include <qprocess.h>
#include <qsystemdetection.h>
#include <qtemporarydir.h>
#include <qtenvironmentvariables.h>
#include <qtestcase.h>
#include <qthread.h>

#include "../filelock.hpp"
#include "../paths.hpp"
#include "../scan.hpp"
#include "../toolsupport.hpp"

namespace {
constexpr auto HOLD_WRITER_LOCK = "--hold-writer-lock";

bool writeFile(const QString& path, const QByteArray& data) {
	auto file = QFile(path);
	return file.open(QFile::WriteOnly) && file.write(data) == data.size();
}

int holdWriterLock(const QString& lockPath) {
	auto file = QFile(lockPath);
	const auto locked = file.open(QFile::WriteOnly)
	                 && qs::core::tryLockFile(&file, 1) == qs::core::FileLockResult::Acquired;

	fputc(locked ? '1' : '0', stdout); // NOLINT
	fflush(stdout);                    // NOLINT
	QThread::msleep(500);
	return 0;
}
} // namespace

void TestToolSupport::initTestCase() {
	QVERIFY(this->runtime.isValid());
	qputenv("XDG_RUNTIME_DIR", this->runtime.path().toUtf8());
	QsPaths::init("tooling-test", "tooling-test", "", "", "");
	QVERIFY(QsPaths::instance()->shellVfsDir());
}

// A shell starting while the tooling command writes must wait for it, or it loads without the
// mirror and its disk cache. Runs first, as the lock is held for the rest of the process.
void TestToolSupport::waitsForOneShotWriter() {
	const auto lockPath = QsPaths::instance()->shellVfsDir()->filePath("tooling.lock");

	auto writer = QProcess();
	writer.start(QCoreApplication::applicationFilePath(), {HOLD_WRITER_LOCK, lockPath});
	QVERIFY(writer.waitForReadyRead());
	QCOMPARE(writer.readAll(), "1");

	using qs::core::QmlToolingSupport;
	QCOMPARE(QmlToolingSupport::lockTooling(), QmlToolingSupport::LockResult::Acquired);
	QVERIFY(writer.waitForFinished());
}

// A fresh clone has no .qmlls.ini, which a launched shell never creates.
void TestToolSupport::writeTooling() {
	auto config = QTemporaryDir();
	QVERIFY(config.isValid());

	auto root = QDir(config.path());
	QVERIFY(root.mkpath("Widgets"));
	QVERIFY(writeFile(root.filePath("shell.qml"), "import QtQuick\nItem {}\n"));
	QVERIFY(writeFile(root.filePath("Widgets/Bar.qml"), "import QtQuick\nItem {}\n"));

	auto scanner = QmlScanner(root);
	scanner.scanQmlRoot(root.filePath("shell.qml"));

	QVERIFY(qs::core::QmlToolingSupport::writeTooling(root, scanner));

	auto vfs = QDir(this->runtime.filePath("quickshell/vfs/tooling-test"));
	QCOMPARE(QFileInfo(root.filePath(".qmlls.ini")).symLinkTarget(), vfs.filePath(".qmlls.ini"));
	QVERIFY(QFileInfo(vfs.filePath(".qmlls.ini")).size() > 0);
	QVERIFY(QFileInfo::exists(vfs.filePath("qs/Widgets/Bar.qml")));
}

void TestToolSupport::symlinkedLibraryDir() {
#ifdef Q_OS_WIN
	QSKIP("QFile::link creates shortcuts on Windows");
#else
	const auto prefix = QTemporaryDir();
	QVERIFY(prefix.isValid());
	const auto root = QDir(prefix.path());
	QVERIFY(root.mkpath("usr/lib64"));
	QVERIFY(QFile::link(root.filePath("usr/lib64"), root.filePath("lib64")));
	QVERIFY(root.mkpath("usr/share/dux-qt-runtime/qml/Quickshell"));
	QVERIFY(writeFile(
	    root.filePath("usr/share/dux-qt-runtime/qml/Quickshell/qmldir"),
	    "module Quickshell\n"
	));

	const auto candidate = root.filePath("lib64/../share/dux-qt-runtime/qml");
	QCOMPARE(
	    qs::core::QmlToolingSupport::findQmlTypesDir({candidate}),
	    root.canonicalPath() + "/usr/share/dux-qt-runtime/qml"
	);
#endif
}

int main(int argc, char** argv) {
	if (argc == 3 && strcmp(argv[1], HOLD_WRITER_LOCK) == 0) { // NOLINT
		return holdWriterLock(QString::fromLocal8Bit(argv[2]));  // NOLINT
	}

	const auto app = QCoreApplication(argc, argv);
	auto test = TestToolSupport();
	return QTest::qExec(&test, argc, argv);
}
