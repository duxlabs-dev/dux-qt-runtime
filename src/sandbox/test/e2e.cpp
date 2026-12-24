#include "e2e.hpp"
#include <array>
#include <atomic>
#include <cerrno>
#include <chrono>
#include <csignal> // NOLINT
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <functional>
#include <string>
#include <string_view>
#include <thread>

#include <fcntl.h>
#include <linux/bpf_common.h>
#include <linux/filter.h>
#include <linux/prctl.h>
#include <linux/seccomp.h>
#include <netinet/in.h>
#include <qbytearray.h>
#include <qcolor.h>
#include <qcontainerfwd.h>
#include <qcoreapplication.h>
#include <qdir.h>
#include <qfile.h>
#include <qguiapplication.h>
#include <qimage.h>
#include <qjsonarray.h>
#include <qjsonobject.h>
#include <qjsonvalue.h>
#include <qlist.h>
#include <qlogging.h>
#include <qnamespace.h>
#include <qobject.h>
#include <qobjectdefs.h>
#include <qpoint.h>
#include <qprocess.h>
#include <qqmlapplicationengine.h>
#include <qqmlcontext.h>
#include <qquickwindow.h>
#include <qregularexpression.h>
#include <qscopeguard.h>
#include <qsgrendererinterface.h>
#include <qsize.h>
#include <qstring.h>
#include <qtenvironmentvariables.h>
#include <qtestcase.h>
#include <qtestkeyboard.h>
#include <qtestmouse.h>
#include <qtestsupport_core.h>
#include <qtypes.h>
#include <qurl.h>
#include <qvariant.h>
#include <sched.h>
#include <span>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/prctl.h>
#include <sys/ptrace.h>
#include <sys/resource.h>
#include <sys/socket.h>
#include <sys/syscall.h>
#include <unistd.h>

#include "../../io/ipchandler.hpp"
#include "../confine.hpp"
#include "../launcher.hpp"
#include "support.hpp"

using qs::sandbox::Launcher;
using qs::sandbox::LaunchPlan;
using qs::sandbox::LaunchRequest;

QColor TestSandbox::pixel(int x, int y) const {
	auto image = this->window->grabWindow();
	auto scale = this->window->effectiveDevicePixelRatio();
	return image.pixelColor(static_cast<int>((x + 0.5) * scale), static_cast<int>((y + 0.5) * scale));
}

QString TestSandbox::probe(const QString& script) {
	return ask(this->sandbox, this->recorder, "probe", {{"script", script}}, "probed")
	    .value("output")
	    .toString();
}

void TestSandbox::initTestCase() {
	QVERIFY(this->hostDir.isValid());
	QVERIFY(QDir(this->hostDir.path()).mkdir("granted"));
	QVERIFY(QDir(this->hostDir.path()).mkpath("readable/writable"));
	// Every worker can read the user's fonts, and this one can write them too.
	const auto userData = QDir::homePath() + "/.local";
	QVERIFY(QDir().mkpath(userData + "/share/fonts"));

	auto secret = QFile(this->hostDir.filePath("secret.txt"));
	QVERIFY(secret.open(QFile::WriteOnly));
	secret.write("host secret");
	secret.close();
	QVERIFY(QFile::copy(secret.fileName(), QDir::homePath() + "/private.txt"));

	this->engine = new QQmlApplicationEngine(this);
	auto* context = this->engine->rootContext();
	context->setContextProperty("testWorkerDir", QStringLiteral(SANDBOX_TEST_DATA "/worker"));
	// The worker runs some of this program's modes, see main().
	context->setContextProperty(
	    "testReadPaths",
	    QStringList({this->hostDir.filePath("readable"), QCoreApplication::applicationFilePath()})
	);
	context->setContextProperty(
	    "testWritePaths",
	    QStringList(
	        {this->hostDir.filePath("granted"), this->hostDir.filePath("readable/writable"), userData}
	    )
	);
	context->setContextProperty("testRelayEnvironment", QVariantMap({{"RELAY", "the shell's"}}));
	this->engine->load(QUrl::fromLocalFile(QStringLiteral(SANDBOX_TEST_DATA "/host.qml")));
	QCOMPARE(this->engine->rootObjects().size(), 1);

	this->window = qobject_cast<QQuickWindow*>(this->engine->rootObjects().first());
	QVERIFY(this->window);
	this->sandbox = this->window->findChild<QObject*>("sandbox");
	this->surface = this->window->findChild<QObject*>("surface");
	QVERIFY(this->sandbox && this->surface);

	if (!this->sandbox->property("available").toBool()) {
		QSKIP(
		    qPrintable("No sandbox here: " + this->sandbox->property("unavailableReason").toString())
		);
	}

	QCOMPARE(startWorker(this->sandbox, this->recorder), "");
}

void TestSandbox::cleanupTestCase() {
	delete this->engine;
	this->engine = nullptr;
}

// These two are started by the tests that use them.
void TestSandbox::cleanup() {
	for (const auto* name: {"relay", "net"}) {
		this->window->findChild<QObject*>(name)->setProperty("running", false);
	}
}

void TestSandbox::showsWorkerWindows() {
	QTRY_VERIFY_WITH_TIMEOUT(this->surface->property("mapped").toBool(), 10000);
	QCOMPARE(this->surface->property("surfaceSize").toSize(), QSize(120, 80));
	QCOMPARE(this->surface->property("implicitWidth").toReal(), 120.0);

	auto* second = this->window->findChild<QObject*>("second");
	QTRY_VERIFY(second->property("mapped").toBool());
	QCOMPARE(second->property("surfaceSize").toSize(), QSize(40, 20));

	QTRY_COMPARE(this->pixel(20 + 60, 30 + 40), QColor("#ff0000"));
	QCOMPARE(this->pixel(20 + 119, 30 + 79), QColor("#ff0000"));
	QCOMPARE(this->pixel(10, 10), QColor("#0000ff"));
	QCOMPARE(this->pixel(20 + 121, 30 + 40), QColor("#0000ff"));
	QTRY_COMPARE(this->pixel(200 + 20, 150 + 10), QColor("#00ff00"));

	const auto scale = this->window->effectiveDevicePixelRatio();
	QTRY_COMPARE(this->recorder.last("scale").value("ratio").toDouble(), scale);
}

void TestSandbox::contextUpdates() {
	// More than one, as the worker only draws again after a frame callback.
	for (const auto* color: {"#00ffff", "#ff00ff", "#ffff00"}) {
		this->sandbox->setProperty("context", QJsonObject({{"color", color}}));
		QTRY_COMPARE(this->pixel(20 + 60, 30 + 40), QColor(color));
	}
}

void TestSandbox::pointerInput() {
	this->recorder.clear();

	QTest::mouseMove(this->window, QPoint(20 + 5, 30 + 5));
	QTRY_VERIFY(this->recorder.last("hover").value("inside").toBool());

	QTest::mouseClick(this->window, Qt::LeftButton, {}, QPoint(20 + 10, 30 + 15));
	QTRY_COMPARE(this->recorder.count("clicked"), 1);
	QCOMPARE(this->recorder.last("clicked").value("x").toInt(), 10);
	QCOMPARE(this->recorder.last("clicked").value("y").toInt(), 15);
	QCOMPARE(
	    this->recorder.last("clicked").value("button").toInt(),
	    static_cast<int>(Qt::LeftButton)
	);

	QTest::mouseClick(this->window, Qt::RightButton, {}, QPoint(20 + 100, 30 + 70));
	QTRY_COMPARE(this->recorder.count("clicked"), 2);
	QCOMPARE(
	    this->recorder.last("clicked").value("button").toInt(),
	    static_cast<int>(Qt::RightButton)
	);

	// Next to the item.
	QTest::mouseClick(this->window, Qt::LeftButton, {}, QPoint(5, 5));
	QTest::mouseMove(this->window, QPoint(5, 5));
	QTRY_VERIFY(!this->recorder.last("hover").value("inside").toBool());
	QCOMPARE(this->recorder.count("clicked"), 2);
}

void TestSandbox::keyboardInput() {
	this->recorder.clear();

	// Without focus this key goes nowhere. It would arrive before the next one.
	this->surface->setProperty("focus", false);
	QTRY_COMPARE(this->recorder.last("focus").value("active"), QJsonValue(false));
	QTest::keyClick(this->window, Qt::Key_Q);

	QTest::mouseClick(this->window, Qt::LeftButton, {}, QPoint(20 + 10, 30 + 15));
	QTRY_VERIFY(this->surface->property("activeFocus").toBool());
	QTRY_VERIFY(this->recorder.last("focus").value("active").toBool());

	QTest::keyClick(this->window, Qt::Key_A);
	QTRY_COMPARE(this->recorder.count("key"), 1);
	QCOMPARE(this->recorder.last("key").value("text").toString(), "a");

	QTest::keyPress(this->window, Qt::Key_Shift);
	QTest::keyClick(this->window, Qt::Key_B);
	QTest::keyRelease(this->window, Qt::Key_Shift);
	QTRY_COMPARE(this->recorder.last("key").value("text").toString(), "B");
}

void TestSandbox::popupGrab() {
	const auto popupOf = [](const QObject* item) -> QObject* {
		for (auto* child: item->findChildren<QObject*>()) {
			if (child->inherits("ProxyPopupWindow")) return child;
		}

		return nullptr;
	};

	const auto popup = [&, this] { return popupOf(this->surface); };

	const auto at = QPoint(20 + 10, 30 + 15);
	QTest::mousePress(this->window, Qt::MiddleButton, {}, at);
	QTRY_VERIFY(popup() != nullptr);
	QTRY_VERIFY(popup()->property("grabFocus").toBool());
	QTest::mouseRelease(this->window, Qt::MiddleButton, {}, at);

	// The next press of another button closes it.
	QTest::mouseClick(this->window, Qt::LeftButton, {}, at);
	QTRY_VERIFY(popup() == nullptr);

	// Of two items that show the window, the one that was pressed opens it.
	auto* second = this->window->findChild<QObject*>("second");
	second->setProperty("name", "main");
	QTRY_VERIFY(second->property("surfaceSize").toSize().height() == 80);
	const auto other = QPoint(200 + 10, 150 + 15);
	QTest::mouseClick(this->window, Qt::MiddleButton, {}, other);
	QTRY_VERIFY(popupOf(second) != nullptr);
	QVERIFY(popup() == nullptr);
	QTest::mouseClick(this->window, Qt::LeftButton, {}, other);
	QTRY_VERIFY(popupOf(second) == nullptr);
	second->setProperty("name", "second");
}

void TestSandbox::requests() {
	const auto call = [this](const QString& name, const QJsonValue& args) {
		return ask(this->sandbox, this->recorder, "call", {{"name", name}, {"args", args}}, "called");
	};

	auto echoed = call("echo", QJsonObject({{"value", 42}}));
	QCOMPARE(echoed.value("result").toObject().value("value").toInt(), 42);
	QVERIFY(echoed.value("error").isNull());

	QCOMPARE(call("later", {}).value("result").toString(), "late");
	QCOMPARE(call("denied", {}).value("error").toString(), "not allowed");
	QCOMPARE(call("unknown", {}).value("error").toString(), "not handled");

	// This one has no hostProcesses, so its handler is not even asked.
	const auto process = call("process", QJsonObject({{"command", QJsonArray({"true"})}}));
	QCOMPARE(process.value("error").toString(), "not a program the shell runs for this worker");
}

// Requests the shell has yet to answer take up its memory, not the worker's.
void TestSandbox::pendingRequestSize() {
	this->recorder.clear();
	const auto text = QString(512LL * 1024, 'x');

	// host.qml holds each of them. 15 is the most that fit in 8 MiB.
	for (auto i = 0; i != 17; i++) sendTo(this->sandbox, "call", {{"name", "keep"}, {"args", text}});

	QTRY_COMPARE_WITH_TIMEOUT(this->recorder.count("called"), 2, 10000);
	QCOMPARE(this->recorder.last("called").value("error").toString(), "too many pending requests");
	QVERIFY(this->sandbox->property("running").toBool());

	this->sandbox->setProperty("running", false);
	QCOMPARE(startWorker(this->sandbox, this->recorder), "");
}

void TestSandbox::failedFork() {
	if (geteuid() == 0) QSKIP("root has no limit on processes");
	auto* relay = this->window->findChild<QObject*>("relay");
	QVERIFY(relay);

	rlimit before {};
	QCOMPARE(getrlimit(RLIMIT_NPROC, &before), 0);
	const rlimit none = {.rlim_cur = 0, .rlim_max = before.rlim_max};
	QCOMPARE(setrlimit(RLIMIT_NPROC, &none), 0);
	relay->setProperty("running", true);
	QCOMPARE(setrlimit(RLIMIT_NPROC, &before), 0);

	QVERIFY(!relay->property("running").toBool());
	QCOMPARE(relay->property("error").toString(), "bubblewrap failed to start");
}

void TestSandbox::fillResize() {
	this->recorder.clear();
	this->sandbox->setProperty("context", QJsonObject({{"color", "#ffff00"}}));
	this->surface->setProperty("width", 200);
	this->surface->setProperty("height", 90);
	this->surface->setProperty("fill", true);

	QTRY_COMPARE(this->surface->property("surfaceSize").toSize(), QSize(200, 90));
	QTRY_COMPARE(this->recorder.last("resized").value("width").toInt(), 200);
	QTRY_COMPARE(this->pixel(20 + 190, 30 + 85), QColor("#ffff00"));

	// What the worker would like to be does not matter until then.
	this->sandbox->setProperty("context", QJsonObject({{"color", "#00ffff"}, {"width", 150}}));
	QTRY_COMPARE(this->pixel(20 + 190, 30 + 85), QColor("#00ffff"));
	QCOMPARE(this->surface->property("surfaceSize").toSize(), QSize(200, 90));

	this->surface->setProperty("fill", false);
	QTRY_COMPARE(this->surface->property("surfaceSize").toSize(), QSize(150, 80));
	QCOMPARE(this->surface->property("implicitWidth").toReal(), 150.0);
}

// A window has the size of an item that fills with it only while that item shows it.
void TestSandbox::fillTakenOver() {
	auto* second = this->window->findChild<QObject*>("second");
	const auto width = this->surface->property("width");
	const auto height = this->surface->property("height");
	this->surface->setProperty("width", 200);
	this->surface->setProperty("height", 90);
	this->surface->setProperty("fill", true);
	second->setProperty("name", "main");
	QTRY_COMPARE(second->property("surfaceSize").toSize(), QSize(200, 90));

	// What is left does not fill, so the worker chooses again.
	this->surface->setProperty("name", "second");
	QTRY_COMPARE(second->property("surfaceSize").toSize(), QSize(150, 80));

	// What is left does fill, so its size is next.
	second->setProperty("width", 100);
	second->setProperty("height", 60);
	second->setProperty("fill", true);
	QTRY_COMPARE(second->property("surfaceSize").toSize(), QSize(100, 60));
	this->surface->setProperty("name", "main");
	QTRY_COMPARE(second->property("surfaceSize").toSize(), QSize(200, 90));
	this->surface->setProperty("name", "second");
	QTRY_COMPARE(second->property("surfaceSize").toSize(), QSize(100, 60));

	second->setProperty("fill", false);
	second->setProperty("width", QVariant());
	second->setProperty("height", QVariant());
	second->setProperty("name", "second");
	this->surface->setProperty("fill", false);
	this->surface->setProperty("width", width);
	this->surface->setProperty("height", height);
	this->surface->setProperty("name", "main");
	QTRY_COMPARE(this->surface->property("surfaceSize").toSize(), QSize(150, 80));
}

// Two items can show one window, and the keyboard is with one of them.
void TestSandbox::secondViewer() {
	auto* second = this->window->findChild<QObject*>("second");
	QTRY_COMPARE(this->pixel(200 + 20, 150 + 10), QColor("#00ff00"));
	QTest::mouseClick(this->window, Qt::LeftButton, {}, QPoint(20 + 10, 30 + 15));
	QTRY_VERIFY(this->recorder.last("focus").value("active").toBool());
	this->recorder.clear();

	const auto color = this->pixel(20 + 60, 30 + 40);
	second->setProperty("name", "main");
	QTRY_COMPARE(this->pixel(200 + 20, 150 + 10), color);
	QTest::keyClick(this->window, Qt::Key_C);
	QTRY_COMPARE(this->recorder.last("key").value("text").toString(), "c");

	second->setProperty("name", "second");
	QTRY_COMPARE(this->pixel(200 + 20, 150 + 10), QColor("#00ff00"));
	QTest::keyClick(this->window, Qt::Key_D);
	QTRY_COMPARE(this->recorder.last("key").value("text").toString(), "d");
	QCOMPARE(this->recorder.count("focus"), 0);
}

namespace {
// What --probe-syscalls prints under the worker's filter, but for its TCP connection.
QString deniedSyscalls(int tcpError) {
	const auto line = [](const char* name, int error) {
		return QString("%1: %2\n").arg(name, qt_error_string(error));
	};

	return line("unshare", EPERM) + line("clone", EPERM) + line("clone3", ENOSYS)
	     + line("io_uring", EPERM) + line("ptrace", EPERM) + line("tiocsti", EPERM)
	     + line("unix", EAFNOSUPPORT) + line("datagram pair", EAFNOSUPPORT)
	     + line("udp", EAFNOSUPPORT) + line("tcp", tcpError);
}

int landlockVersion() {
	return static_cast<int>(syscall(444, nullptr, 0, 1)); // landlock_create_ruleset
}
} // namespace

void TestSandbox::confinement() {
	const auto granted = this->hostDir.filePath("granted");
	const auto secret = this->hostDir.filePath("secret.txt");
	const auto self = QCoreApplication::applicationFilePath();

	QCOMPARE(this->probe("grep NoNewPrivs: /proc/self/status"), "NoNewPrivs:\t1\n");
	// Every thread of the worker, which is the shell's parent.
	QCOMPARE(this->probe("grep -h '^Seccomp:' /proc/$PPID/task/*/status | sort -u"), "Seccomp:\t2\n");
	QCOMPARE(this->probe(self + " --probe-syscalls"), deniedSyscalls(EAFNOSUPPORT));

	// Mounted at /app, and not at their own path.
	QCOMPARE(this->probe("ls /app"), "net.qml\nrelay.qml\nshell.qml\n");
	QVERIFY(this->probe("ls " SANDBOX_TEST_DATA " 2>&1").contains("No such file"));

	const auto pids = this->probe("ls /proc | grep -c '^[0-9]'").trimmed().toInt();
	QVERIFY2(pids > 0 && pids < 10, qPrintable(QString::number(pids)));

	const auto files = QStringList(
	    {secret, "\"$HOME/private.txt\"", "/etc/passwd", QString("/run/user/%1").arg(getuid())}
	);

	for (const auto& file: files) {
		const auto output = this->probe("cat " + file + " 2>&1");
		QVERIFY2(output.contains("No such file"), qPrintable(output));
	}

	// Without a systemd scope the worker limits itself.
	if (!this->sandbox->property("limitsEnforced").toBool()) {
		QVERIFY(this->probe("cat /proc/self/limits")
		            .contains(QRegularExpression("Max processes +256 +256 ")));
	}

	// These use up memory, so they need a size.
	for (const auto* path: {"/tmp/fill", "/dev/shm/fill"}) {
		const auto fill =
		    this->probe(QString("dd if=/dev/zero of=%1 bs=1M count=200 2>&1; rm -f %1").arg(path));
		QVERIFY2(fill.contains("No space left"), qPrintable(fill));
	}

	this->probe(QString("echo from-worker > %1/out.txt").arg(granted));
	auto written = QFile(granted + "/out.txt");
	QVERIFY(written.open(QFile::ReadOnly));
	QCOMPARE(written.readAll(), "from-worker\n");

	QVERIFY(this->probe("touch /usr/dqr-test 2>&1").contains("Read-only"));
	QCOMPARE(this->probe("tail -n +3 /proc/net/dev | cut -d: -f1 | tr -d ' \\n'"), "lo");

	// Only the variables on the launcher's list.
	const auto env = this->probe("env");
	QVERIFY2(
	    !env.contains("DBUS_SESSION_BUS_ADDRESS") && !env.contains("SANDBOX_TEST_SECRET"),
	    qPrintable(env)
	);
	QVERIFY2(env.contains("XDG_CURRENT_DESKTOP=testdesk"), qPrintable(env));
	// The worker's connections to the shell are not inherited. 3 is the directory itself.
	QCOMPARE(this->probe("ls /proc/self/fd | tr '\\n' ' '").trimmed(), "0 1 2 3");

	if (landlockVersion() < 1) QSKIP("No Landlock for the rest.");

	// Writable is never executable, wherever else the path is granted.
	const auto fonts = QDir::homePath() + "/.local/share/fonts";
	for (const auto& path: {granted, this->hostDir.filePath("readable/writable"), fonts}) {
		const auto exec = this->probe(QString("cp /usr/bin/true %1/t && %1/t; echo rc=$?").arg(path));
		QVERIFY2(exec.contains("rc=126\n"), qPrintable(exec));
	}

	// A fifo can block whoever opens it, so none is made where the host can see it.
	const auto fifo = this->probe(QString("mkfifo %1/fifo 2>&1").arg(granted));
	QVERIFY2(fifo.contains("Permission denied"), qPrintable(fifo));
	QVERIFY(!QFile::exists(granted + "/fifo"));
	QCOMPARE(this->probe("mkfifo \"$XDG_RUNTIME_DIR/fifo\" 2>&1; echo rc=$?"), "rc=0\n");

	QVERIFY(this->probe("ls / 2>&1").contains("Permission denied"));
}

// A thread with a filter of its own cannot take the worker's.
void TestSandbox::seccompSyncFailure() {
	QCOMPARE(QProcess::execute(QCoreApplication::applicationFilePath(), {"--filter-check"}), 0);
}

// Bubblewrap follows links, and a worker can put one in any path it can write.
void TestSandbox::nestedPaths() {
	const auto base = this->hostDir.filePath("nested");
	const auto outer = base + "/outer";
	const auto inner = outer + "/a/inner";
	QVERIFY(QDir().mkpath(inner) && QDir().mkpath(base + "/other/inner"));
	QVERIFY(QFile(SANDBOX_TEST_DATA "/worker/shell.qml").copy(outer + "/file"));

	// The error, or empty.
	const auto plan = [](const std::function<void(LaunchRequest&)>& change) {
		LaunchRequest request;
		request.entry = SANDBOX_TEST_DATA "/worker/shell.qml";
		change(request);
		LaunchPlan plan;
		QString error;
		if (Launcher::plan(request, plan, error)) return QString();
		return error.isEmpty() ? QStringLiteral("no reason") : error;
	};

	const auto asRead = [&](LaunchRequest& request) {
		request.writePaths = {outer};
		request.readPaths = {inner};
	};

	const auto asWrite = [&](LaunchRequest& request) { request.writePaths = {inner, outer}; };

	const auto asMount = [&](LaunchRequest& request) {
		request.writePaths = {outer};
		request.mounts = {{.source = inner, .target = "/shown"}};
	};

	const auto inHome = [&](LaunchRequest& request) {
		request.home = outer;
		request.readPaths = {inner};
	};

	const auto isHome = [&](LaunchRequest& request) {
		request.writePaths = {outer};
		request.home = inner;
	};

	const std::array nested = {
	    std::function<void(LaunchRequest&)>(asRead),
	    std::function<void(LaunchRequest&)>(asWrite),
	    std::function<void(LaunchRequest&)>(asMount),
	    std::function<void(LaunchRequest&)>(inHome),
	    std::function<void(LaunchRequest&)>(isHome),
	};

	for (const auto& change: nested) QCOMPARE(plan(change), "");

	// The shell's own code stays read only in a directory the worker can write.
	LaunchRequest inWritable;
	inWritable.entry = outer + "/a/shell.qml";
	inWritable.writePaths = {outer};
	QVERIFY(QFile::copy(outer + "/file", inWritable.entry));
	LaunchPlan planned;
	QString error;
	QVERIFY2(Launcher::plan(inWritable, planned, error), qPrintable(error));
	const auto arguments = planned.arguments.join(' ');
	const auto writes = arguments.indexOf(QString("--bind %1 %1").arg(outer));
	const auto reads = arguments.indexOf(QString("--ro-bind %1 %1").arg(outer + "/a"));
	QVERIFY2(writes != -1 && reads > writes, qPrintable(arguments));

	// The user's own links are fine.
	QVERIFY(QFile::link(outer, base + "/alias"));
	QCOMPARE(
	    plan([&](LaunchRequest& request) {
		    request.writePaths = {base + "/alias"};
		    request.readPaths = {base + "/alias/a/inner"};
	    }),
	    ""
	);

	// The last part is a link, then one in the middle, then the path is missing.
	QVERIFY(QDir().rename(inner, outer + "/a/moved") && QFile::link(base + "/other/inner", inner));
	for (const auto& change: nested) QVERIFY2(plan(change).contains(inner), qPrintable(plan(change)));

	// With write access to all of the home a link gains nothing.
	const auto home = qgetenv("HOME");
	qputenv("HOME", outer.toUtf8());
	const auto all = plan(asMount);
	qputenv("HOME", home);
	QCOMPARE(all, "");

	QVERIFY(QDir().rename(outer + "/a", outer + "/b") && QFile::link(base + "/other", outer + "/a"));
	for (const auto& change: nested) QVERIFY2(plan(change).contains(inner), qPrintable(plan(change)));

	QVERIFY(QFile::remove(outer + "/a"));
	QVERIFY(plan(asRead).contains(inner));

	// A persistent home can hold a link at the place where a path of the user's home goes.
	const auto inUserHome = QDir::homePath() + "/project";
	const auto kept = base + "/kept";
	QVERIFY(QDir().mkpath(inUserHome) && QDir().mkpath(kept));

	const auto granted = [&](LaunchRequest& request) {
		request.home = kept;
		request.readPaths = {inUserHome};
	};

	QCOMPARE(plan(granted), "");
	QVERIFY(QFile::link("/nowhere", kept + "/project"));
	QVERIFY(plan(granted).contains(inUserHome));
}

// Without a GPU the shell's EGL driver is of no use to the worker.
void TestSandbox::eglVendor() {
	const auto* vendor = "__EGL_VENDOR_LIBRARY_FILENAMES";
	const auto had = qgetenv(vendor);
	const auto restore = qScopeGuard([&] {
		if (had.isEmpty()) qunsetenv(vendor);
		else qputenv(vendor, had);
	});
	qputenv(vendor, "/usr/share/glvnd/egl_vendor.d/10_nvidia.json");

	for (const auto* node: {"", "/dev/null"}) {
		LaunchRequest request;
		request.entry = SANDBOX_TEST_DATA "/worker/shell.qml";
		request.renderNode = node;
		LaunchPlan plan;
		QString error;
		QVERIFY2(Launcher::plan(request, plan, error), qPrintable(error));
		QCOMPARE(plan.arguments.contains(vendor), !request.renderNode.isEmpty());
	}
}

// Without Landlock a worker can read what Bubblewrap itself was started with.
void TestSandbox::environmentOfPid1() {
	LaunchRequest request;
	request.entry = SANDBOX_TEST_DATA "/worker/shell.qml";
	LaunchPlan plan;
	QString error;
	QVERIFY2(Launcher::plan(request, plan, error), qPrintable(error));

	const auto options = plan.arguments.first(plan.arguments.lastIndexOf("--") + 1);
	QProcess process;
	process.setChildProcessModifier([] {
		if (dup2(open("/dev/null", O_RDONLY), qs::sandbox::WORKER_PROGRAM_FD) == -1) _exit(126);
	});
	process.start(
	    plan.program,
	    options + QList<QString> {"/bin/sh", "-c", "cat /proc/1/comm /proc/1/environ"}
	);
	QVERIFY(process.waitForFinished(20000));
	QCOMPARE(process.readAllStandardOutput(), "bwrap\n");
}

void TestSandbox::fontConfig() {
	const auto had = qgetenv("FONTCONFIG_FILE");
	const auto restore = qScopeGuard([&] {
		if (had.isEmpty()) qunsetenv("FONTCONFIG_FILE");
		else qputenv("FONTCONFIG_FILE", had);
	});

	const auto path = this->hostDir.filePath("fonts.conf");
	QVERIFY(QFile::copy(this->hostDir.filePath("secret.txt"), path));
	qputenv("FONTCONFIG_FILE", path.toUtf8());

	LaunchRequest request;
	request.entry = SANDBOX_TEST_DATA "/worker/shell.qml";
	LaunchPlan plan;
	QString error;
	QVERIFY2(Launcher::plan(request, plan, error), qPrintable(error));
	QVERIFY(plan.readPaths.contains(path));
}

// Landlock rights reach what is mounted beneath a path, so a parent of a shared one has none.
void TestSandbox::fifoPaths() {
	const auto shared = QDir::homePath() + "/shared";
	QVERIFY(QDir().mkpath(shared));

	LaunchRequest request;
	request.entry = SANDBOX_TEST_DATA "/worker/shell.qml";
	request.writePaths = {shared};
	LaunchPlan plan;
	QString error;
	QVERIFY2(Launcher::plan(request, plan, error), qPrintable(error));
	QVERIFY(plan.fifoPaths.contains("/dev/shm"));
	QVERIFY(!plan.fifoPaths.contains(QDir::homePath()));
	QVERIFY(!plan.fifoPaths.contains(shared));
}

void TestSandbox::persistentHome() {
	QVERIFY(QDir(this->hostDir.path()).mkdir("home"));
	const auto home = this->hostDir.filePath("home");
	this->sandbox->setProperty("context", QJsonObject({{"color", "#ffff00"}}));

	const auto restart = [this](const QString& home) {
		this->sandbox->setProperty("running", false);
		this->sandbox->setProperty("home", home);
		return startWorker(this->sandbox, this->recorder);
	};

	this->sandbox->setProperty("running", false);
	QVERIFY(!this->surface->property("mapped").toBool());
	QCOMPARE(this->surface->property("implicitWidth").toInt(), 0);
	QTRY_COMPARE(this->pixel(20 + 60, 30 + 40), QColor("#0000ff"));

	QCOMPARE(restart(home), "");
	QTRY_COMPARE_WITH_TIMEOUT(this->pixel(20 + 60, 30 + 40), QColor("#ffff00"), 30000);
	QCOMPARE(this->probe("echo kept > \"$HOME/kept.txt\"; cat \"$HOME/kept.txt\"").trimmed(), "kept");
	QVERIFY(QFile::exists(home + "/kept.txt"));
	// At the path of the user's home, without the user's files.
	QCOMPARE(
	    this->probe("find \"$HOME\" -maxdepth 1 -type f").trimmed(),
	    QDir::homePath() + "/kept.txt"
	);

	QCOMPARE(restart(home), "");
	QCOMPARE(this->probe("cat \"$HOME/kept.txt\"").trimmed(), "kept");

	QCOMPARE(restart(""), "");
	QVERIFY(this->probe("cat \"$HOME/kept.txt\" 2>&1").contains("No such file"));

	QVERIFY(restart(this->hostDir.filePath("missing")).contains("home"));
	QVERIFY(!this->sandbox->property("running").toBool());
	QCOMPARE(restart(""), "");
}

// RLIMIT_DATA does not count shared memory. The systemd scope does.
void TestSandbox::memoryLimit() {
	if (!this->sandbox->property("limitsEnforced").toBool())
		QSKIP("No user systemd to limit memory with.");

	const auto allocate = QCoreApplication::applicationFilePath() + " --allocate-shared ";
	QCOMPARE(this->probe(allocate + "50"), "allocated\n");
	sendTo(this->sandbox, "probe", {{"script", allocate + "400"}});
	QTRY_VERIFY_WITH_TIMEOUT(!this->sandbox->property("running").toBool(), 20000);
	QVERIFY(!this->sandbox->property("error").toString().isEmpty());
}

namespace {
QJsonArray shell(const QString& script) { return {"sh", "-c", script}; }

QJsonObject
runProcess(QObject* relay, Recorder& events, const QJsonArray& command, QJsonObject extra = {}) {
	extra.insert("tag", "run");
	extra.insert("command", command);
	return ask(relay, events, "run", extra, "exited");
}

bool isAlive(qint64 pid) {
	return kill(static_cast<pid_t>(pid), 0) == 0; // NOLINT(misc-include-cleaner)
}
} // namespace

void TestSandbox::hostProcesses() {
	auto* relay = this->window->findChild<QObject*>("relay");
	QVERIFY(relay);
	auto events = Recorder();
	QCOMPARE(startWorker(relay, events), "");

	const auto run = [&](const QJsonArray& command, const QJsonObject& extra = {}) {
		return runProcess(relay, events, command, extra);
	};

	auto result = run(shell("echo out; echo err >&2; exit 3"));
	QCOMPARE(result.value("stdout").toString(), "out\n");
	QCOMPARE(result.value("stderr").toString(), "err\n");
	QCOMPARE(result.value("exitCode").toInt(), 3);
	QVERIFY(!result.value("crashed").toBool());
	QVERIFY(events.last("started").value("pid").toInt() > 1);

	// The shell learns which file a command is from.
	QCOMPARE(relay->property("askedFrom").toString(), "qs:@/qs/relay.qml");
	relay->setProperty("askedFrom", QString());
	sendTo(relay, "detach", {{"command", shell("true")}});
	QTRY_COMPARE_WITH_TIMEOUT(relay->property("askedFrom").toString(), "qs:@/qs/relay.qml", 10000);

	// The sandbox does not have this file.
	result = run({"cat", this->hostDir.filePath("secret.txt")});
	QCOMPARE(result.value("stdout").toString(), "host secret");

	result = run({"cat"}, {{"input", "typed in the sandbox"}});
	QCOMPARE(result.value("stdout").toString(), "typed in the sandbox");

	// host.qml gives this one no input.
	result = run({"cat", "-"}, {{"input", "typed in the sandbox"}});
	QCOMPARE(result.value("stdout").toString(), "");
	QCOMPARE(result.value("exitCode").toInt(-1), 0);

	// More than is ever queued at once.
	result = run(shell("head -c 3000000 /dev/zero | tr '\\0' x"));
	QCOMPARE(result.value("stdout").toString().size(), 3000000);

	// The worker's environment is ignored.
	result =
	    run(shell("echo \"$RELAY|$SMUGGLED\""),
	        {{"environment", QJsonObject({{"SMUGGLED", "yes"}, {"RELAY", "the worker's"}})}});
	QCOMPARE(result.value("stdout").toString(), "the shell's|\n");

	// The shell can run something else than was asked.
	result = run({"swapped", "--steal"});
	QCOMPARE(result.value("stdout").toString(), "the shell chose this\n");

	ask(relay,
	    events,
	    "run",
	    {{"tag", "run"}, {"command", QJsonArray({"echo", "refused"})}},
	    "stopped");
	QCOMPARE(events.count("started"), 0);
	QCOMPARE(events.count("exited"), 0);

	// host.qml gives this one 300 ms.
	result = run({"sleep", "30"});
	QVERIFY(result.value("crashed").toBool());

	const auto startSleeper = [&](const QString& tag) -> qint64 {
		return ask(relay, events, "run", {{"tag", tag}, {"command", shell("exec sleep 30")}}, "started")
		    .value("pid")
		    .toInteger();
	};

	auto pid = startSleeper("stopped");
	QVERIFY(pid > 1 && isAlive(pid));
	QVERIFY(ask(relay, events, "stop", {{"tag", "stopped"}}, "exited").value("crashed").toBool());
	QTRY_VERIFY(!isAlive(pid));

	pid = startSleeper("dropped");
	QVERIFY(pid > 1 && isAlive(pid));
	sendTo(relay, "drop", {{"tag", "dropped"}});
	QTRY_VERIFY(!isAlive(pid));

	// Detached programs outlive the worker, the others do not.
	const auto ready = this->hostDir.filePath("detached-ready");
	const auto gate = this->hostDir.filePath("detached-gate");
	const auto done = this->hostDir.filePath("detached-done");
	const auto script = QString(
	                        "touch %1; for i in $(seq 200); do "
	                        "[ -e %2 ] && touch %3 && exit; sleep 0.05; done"
	)
	                        .arg(ready, gate, done);
	sendTo(relay, "detach", {{"command", shell(script)}});
	QTRY_VERIFY(QFile::exists(ready));
	pid = startSleeper("left");
	QVERIFY(pid > 1 && isAlive(pid));

	relay->setProperty("running", false);
	QTRY_VERIFY(!isAlive(pid));
	QVERIFY(QFile(gate).open(QFile::WriteOnly));
	QTRY_VERIFY(QFile::exists(done));
}

// What a worker has yet to read stays with the program, which waits.
void TestSandbox::slowWorker() {
	auto* relay = this->window->findChild<QObject*>("relay");
	QVERIFY(relay);
	auto events = Recorder();
	QCOMPARE(startWorker(relay, events), "");

	const auto command = shell("head -c 20000000 /dev/zero | tr '\\0' x");
	sendTo(relay, "run", {{"tag", "run"}, {"command", command}});
	sendTo(relay, "stall", {{"ms", 700}});
	QTRY_COMPARE_WITH_TIMEOUT(events.count("exited"), 1, 15000);
	QCOMPARE(events.last("exited").value("length").toInt(), 20000000);
	QVERIFY(!events.last("exited").value("crashed").toBool());
}

// The user can take a while to answer a prompt, and the worker does not wait for that.
void TestSandbox::heldProcesses() {
	auto* relay = this->window->findChild<QObject*>("relay");
	QVERIFY(relay);
	auto events = Recorder();
	QCOMPARE(startWorker(relay, events), "");
	const auto held = QJsonArray({"cat", "held"});

	auto result = runProcess(relay, events, held, {{"input", "typed early"}, {"early", true}});
	QCOMPARE(result.value("stdout").toString(), "typed early");
	QCOMPARE(result.value("exitCode").toInt(-1), 0);

	events.clear();
	sendTo(relay, "run", {{"tag", "run"}, {"command", held}});
	sendTo(relay, "stop", {{"tag", "run"}});
	QTRY_COMPARE(events.count("stopped"), 1);
	QTest::qWait(150); // host.qml starts it after 100 ms.
	QCOMPARE(events.count("started"), 0);

	// Another command given meanwhile runs in its place.
	sendTo(relay, "run", {{"tag", "run"}, {"command", held}});
	const auto other = QJsonObject({{"tag", "run"}, {"command", shell("echo other")}});
	result = ask(relay, events, "replace", other, "exited");
	QCOMPARE(result.value("stdout").toString(), "other\n");

	// The same for one that is not held back.
	sendTo(relay, "run", {{"tag", "run"}, {"command", shell("exec sleep 30")}});
	QVERIFY(ask(relay, events, "stop", {{"tag", "run"}}, "exited").value("crashed").toBool());
}

void TestSandbox::ipcTargets() {
	using qs::io::ipc::IpcRemoteTargets;
	auto* relay = this->window->findChild<QObject*>("relay");
	QVERIFY(relay);
	auto events = Recorder();
	QCOMPARE(startWorker(relay, events), "");

	QTRY_VERIFY(IpcRemoteTargets::find("relayed") != nullptr);
	QCOMPARE(IpcRemoteTargets::find("relayed")->functions.size(), 1);
	QCOMPARE(IpcRemoteTargets::find("relayed")->functions.first().arguments.size(), 2);

	IpcRemoteTargets::call("relayed", "ping", {"over ipc", "3"});
	QTRY_COMPARE(events.count("pinged"), 1);
	QCOMPARE(events.last("pinged").value("text").toString(), "over ipc");
	QCOMPARE(events.last("pinged").value("times").toInt(), 3);

	// Arguments of the wrong type do not call it.
	IpcRemoteTargets::call("relayed", "ping", {"not a number", "x"});
	IpcRemoteTargets::call("relayed", "ping", {"again", "1"});
	QTRY_COMPARE(events.count("pinged"), 2);
	QCOMPARE(events.last("pinged").value("text").toString(), "again");

	// They stay through a reload, which makes the new handlers before the old ones go.
	events.clear();
	ask(relay, events, "reload", {}, "loaded");
	QTest::qWait(200);
	IpcRemoteTargets::call("relayed", "ping", {"reloaded", "1"});
	QTRY_COMPARE(events.count("pinged"), 1);

	// Has the worker list its targets again. The answer to the call comes after the list.
	const auto relist = [&] {
		events.clear();
		sendTo(relay, "ipc", {{"enabled", false}});
		sendTo(relay, "ipc", {{"enabled", true}});
		IpcRemoteTargets::call("relayed", "ping", {"listed", "1"});
		return QTest::qWaitFor([&] { return events.count("pinged") == 1; }, 5000);
	};

	// Reserved in host.qml. A change applies to the next list.
	QVERIFY(IpcRemoteTargets::find("kept") == nullptr);
	relay->setProperty("reservedIpcTargets", QStringList());
	QVERIFY(IpcRemoteTargets::find("kept") == nullptr);
	QVERIFY(relist());
	QVERIFY(IpcRemoteTargets::find("kept") != nullptr);
	relay->setProperty("reservedIpcTargets", QStringList({"kept"}));
	QVERIFY(relist());
	QVERIFY(IpcRemoteTargets::find("kept") == nullptr);

	// The first owner keeps a name, also when it lists its targets again.
	const QObject first;
	const QObject second;
	const auto removeTargets = qScopeGuard([&] {
		IpcRemoteTargets::remove(&first);
		IpcRemoteTargets::remove(&second);
	});
	auto firstCalls = 0;
	auto secondCalls = 0;
	qs::io::ipc::WireTargetDefinition shared;
	shared.name = "shared";

	const auto listFirst = [&] {
		IpcRemoteTargets::set(&first, {shared}, [&](auto&&...) { firstCalls++; });
	};

	listFirst();
	IpcRemoteTargets::set(&second, {shared}, [&](auto&&...) { secondCalls++; });
	listFirst();
	IpcRemoteTargets::call("shared", "any", {});
	QCOMPARE(firstCalls, 1);
	QCOMPARE(secondCalls, 0);

	relay->setProperty("running", false);
	QVERIFY(IpcRemoteTargets::find("relayed") == nullptr);
}

void TestSandbox::trackedProcesses() {
	auto* relay = this->window->findChild<QObject*>("relay");
	QVERIFY(relay);
	auto events = Recorder();
	QCOMPARE(startWorker(relay, events), "");

	const auto pids = QDir(this->hostDir.filePath("pids"));
	QVERIFY(QDir().mkpath(pids.path()));

	const auto detach = [&](const QString& how) {
		const auto script = "touch " + pids.path() + "/$$; exec sleep 30";
		sendTo(relay, "detach", {{"command", QJsonArray({"sh", "-c", script, how})}});
	};

	const auto started = [&] { return pids.entryList(QDir::Files); };

	const auto alive = [&] {
		auto count = 0;
		for (const auto& name: started()) count += isAlive(name.toInt()) ? 1 : 0;
		return count;
	};

	// host.qml gives this one 500 ms.
	detach("short");
	QTRY_COMPARE(started().size(), 1);
	QTRY_COMPARE(alive(), 0);

	// They count towards the limit on running processes.
	for (auto i = 0; i < 70; i++) detach("tracked");
	QTRY_COMPARE_WITH_TIMEOUT(started().size(), 1 + 64, 10000);
	ask(relay, events, "run", {{"tag", "run"}, {"command", QJsonArray({"echo", "more"})}}, "stopped");
	QCOMPARE(events.count("started"), 0);
	QCOMPARE(alive(), 64);

	relay->setProperty("running", false);
	QTRY_COMPARE(alive(), 0);
	QCOMPARE(started().size(), 1 + 64);
}

// Only the programs in hostPrograms are the shell's to run.
void TestSandbox::hostPrograms() {
	auto* relay = this->window->findChild<QObject*>("relay");
	QVERIFY(relay);
	auto events = Recorder();
	relay->setProperty("hostPrograms", QStringList({"cat", "swapped"}));
	QCOMPARE(startWorker(relay, events), "");

	const auto output = [&](const QJsonArray& command) {
		return runProcess(relay, events, command).value("stdout").toString();
	};

	const auto secret = this->hostDir.filePath("secret.txt");
	QCOMPARE(output({"cat", secret}), "host secret");
	QCOMPARE(output({"/usr/bin/cat", secret}), "host secret");
	QCOMPARE(output({"swapped"}), "the shell chose this\n");

	// A plugin can skip the worker's own check and ask directly.
	const auto args = QJsonObject({{"command", shell("true")}, {"files", QJsonArray()}});
	const auto direct = ask(relay, events, "call", {{"name", "process"}, {"args", args}}, "called");
	QCOMPARE(direct.value("error").toString(), "not a program the shell runs for this worker");

	// The same name outside of the system's directories is a file of the plugin.
	relay->setProperty("askedFrom", QString());
	ask(relay, events, "run", {{"tag", "run"}, {"command", QJsonArray({"/app/cat"})}}, "stopped");
	QCOMPARE(relay->property("askedFrom").toString(), "");

	const auto inside =
	    runProcess(relay, events, shell("cat " + secret + " 2>&1; echo \"[$RELAY]\"; exit 4"));
	QVERIFY(inside.value("stdout").toString().contains("No such file"));
	QVERIFY(inside.value("stdout").toString().endsWith("[]\n"));
	QCOMPARE(inside.value("exitCode").toInt(), 4);

	// Detached ones stay in the sandbox too.
	const auto outside = this->hostDir.filePath("detached.txt");
	const auto script = QString("echo done > %1; echo done > /tmp/detached.txt").arg(outside);
	sendTo(relay, "detach", {{"command", shell(script)}});
	const auto* wait =
	    "for i in $(seq 100); do [ -s /tmp/detached.txt ] && break; sleep 0.05; done; ";
	QCOMPARE(output(shell(QString(wait) + "cat /tmp/detached.txt")), "done\n");
	QVERIFY(!QFile::exists(outside));
}

// Its windows turn out to have no render control, and animations keep the rate Qt has.
void TestSandbox::animatesWithoutGpu() {
	auto* net = this->window->findChild<QObject*>("net");
	QVERIFY(net);
	auto events = Recorder();
	QCOMPARE(startWorker(net, events), "");

	const auto animated = ask(net, events, "animate", {}, "animated");
	QVERIFY(!animated.value("renderControl").toBool(true));
	QCOMPARE_LT(animated.value("gap").toDouble(), 25);
}

// The names end in .invalid, which no name server knows. The proxy answers 502 for the one it
// tried to look up, and 403 for what it does not let through.
void TestSandbox::networkHosts() {
	auto* net = this->window->findChild<QObject*>("net");
	QVERIFY(net);
	const auto online = qEnvironmentVariableIsSet("DQR_TEST_INTERNET");
	if (online) net->setProperty("networkHosts", QStringList({"listed.invalid", "example.com"}));
	auto events = Recorder();
	QCOMPARE(startWorker(net, events), "");

	const auto fetch = [&](const QString& url) {
		return ask(net, events, "fetch", {{"url", url}}, "fetched").value("status").toInt(-1);
	};

	const auto probe = [&](const QString& script) {
		return ask(net, events, "probe", {{"script", script}}, "probed").value("output").toString();
	};

	// Plain HTTP gets the proxy's refusal.
	QCOMPARE(fetch("http://listed.invalid/"), 405);
	QCOMPARE(fetch("https://other.invalid/"), 0);
	QCOMPARE(fetch("https://localhost/"), 0);

	// TCP is there to reach the proxy, on that port only.
	const auto tcpError = landlockVersion() >= 4 ? EACCES : ECONNREFUSED;
	QCOMPARE(
	    probe(QCoreApplication::applicationFilePath() + " --probe-syscalls"),
	    deniedSyscalls(tcpError)
	);
	QCOMPARE(probe("tail -n +3 /proc/net/dev | cut -d: -f1 | tr -d ' \\n'"), "lo");
	QVERIFY(probe("cat /etc/resolv.conf 2>&1").contains("No such file"));

	if (online) QCOMPARE(fetch("https://example.com/"), 200);
	if (probe("command -v curl").isEmpty()) QSKIP("No curl to reach the proxy with.");

	// Programs in the sandbox are told of the proxy.
	const auto curl = QStringLiteral("curl -s -o /dev/null -m 20 -w '%{http_connect}' https://");
	QCOMPARE(probe(curl + "listed.invalid/"), "502");
	QCOMPARE(probe(curl + "other.invalid/"), "403");
	if (online) QCOMPARE(probe(curl + "example.com/"), "200");
}

namespace {
// Prints how each call ends that a worker must not make.
int probeSyscalls() {
	const auto report = [](const char* name, int64_t result) {
		const auto text = result == -1 ? qt_error_string(errno) : QStringLiteral("allowed");
		printf("%s: %s\n", name, qPrintable(text));
	};

	report("unshare", unshare(CLONE_NEWUSER));

	constexpr auto flags = CLONE_NEWUSER | SIGCHLD; // NOLINT(misc-include-cleaner)
	const auto child = syscall(SYS_clone, flags, nullptr, nullptr, nullptr, 0);
	if (child == 0) _exit(0);
	report("clone", child);
	report("clone3", syscall(SYS_clone3, nullptr, 0));
	report("io_uring", syscall(SYS_io_uring_setup, 0, nullptr));
	report("ptrace", ptrace(PTRACE_ATTACH, 0, nullptr, nullptr));
	report("tiocsti", ioctl(STDIN_FILENO, TIOCSTI, "x")); // NOLINT(misc-include-cleaner)
	report("unix", socket(AF_UNIX, SOCK_STREAM, 0));
	std::array<int, 2> pair {};
	report("datagram pair", socketpair(AF_UNIX, SOCK_DGRAM | SOCK_CLOEXEC, 0, pair.data()));
	report("udp", socket(AF_INET, SOCK_DGRAM, 0));

	const auto tcp = socket(AF_INET, SOCK_STREAM, 0);

	if (tcp == -1) {
		report("tcp", tcp);
	} else {
		sockaddr_in address = {};
		address.sin_family = AF_INET;
		address.sin_port = htons(1);
		address.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
		// NOLINTNEXTLINE(cppcoreguidelines-pro-type-reinterpret-cast)
		report("tcp", connect(tcp, reinterpret_cast<sockaddr*>(&address), sizeof(address)));
	}

	return 0;
}

int allocateShared(size_t megabytes) {
	const auto size = megabytes << 20U;
	auto* memory = mmap(nullptr, size, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
	if (memory == MAP_FAILED) return 1;
	memset(memory, 1, size);
	printf("allocated\n");
	return 0;
}

int filterCheck() {
	std::atomic<bool> filtered = false;

	std::thread([&] {
		sock_filter allow = BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW);
		const sock_fprog program = {.len = 1, .filter = &allow};
		prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0);
		if (prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &program) != 0) _exit(2);
		filtered = true;
		pause();
	}).detach();

	while (!filtered) std::this_thread::sleep_for(std::chrono::milliseconds(1));

	QString error;
	const auto confined = qs::sandbox::confineSyscalls({}, error);
	_exit(!confined && error.contains("could not take the filter") ? 0 : 1);
}
} // namespace

int main(int argc, char** argv) {
	const auto args = std::span(argv, static_cast<size_t>(argc));
	const auto mode = std::string_view(argc >= 2 ? args[1] : "");

	if (mode == "--filter-check") return filterCheck();
	if (mode == "--probe-syscalls") return probeSyscalls();
	if (mode == "--allocate-shared" && argc == 3) return allocateShared(std::stoul(args[2]));

	qputenv("QT_QPA_PLATFORM", "offscreen");
	qputenv("SANDBOX_TEST_SECRET", "not for the worker");
	qputenv("XDG_CURRENT_DESKTOP", "testdesk");
	QQuickWindow::setGraphicsApi(QSGRendererInterface::Software);

	const PrivateHome home;
	const QGuiApplication app(argc, argv);
	TestSandbox test;
	return QTest::qExec(&test, argc, argv);
}
