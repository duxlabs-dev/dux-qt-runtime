#include "e2e.hpp"
#include <algorithm>
#include <array>
#include <atomic>
#include <cerrno>
#include <chrono>
#include <csignal> // NOLINT
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <functional>
#include <memory>
#include <string>
#include <string_view>
#include <thread>
#include <utility>

#include <fcntl.h>
#include <linux/aio_abi.h>
#include <linux/bpf_common.h>
#include <linux/fanotify.h>
#include <linux/filter.h>
#include <linux/prctl.h>
#include <linux/seccomp.h>
#include <netinet/in.h>
#include <qbytearray.h>
#include <qclipboard.h>
#include <qcolor.h>
#include <qcontainerfwd.h>
#include <qcoreapplication.h>
#include <qdir.h>
#include <qevent.h>
#include <qfile.h>
#include <qfileinfo.h>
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
#include <qpointingdevice.h>
#include <qprocess.h>
#include <qqmlapplicationengine.h>
#include <qqmlcontext.h>
#include <qquickitem.h>
#include <qquickwindow.h>
#include <qregularexpression.h>
#include <qscopeguard.h>
#include <qsgrendererinterface.h>
#include <qsignalspy.h>
#include <qsize.h>
#include <qstandardpaths.h>
#include <qstring.h>
#include <qtenvironmentvariables.h>
#include <qtestcase.h>
#include <qtestkeyboard.h>
#include <qtestmouse.h>
#include <qtestsupport_core.h>
#include <qtesttouch.h>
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
#include "../sandbox.hpp"
#include "../surfaceitem.hpp"
#include "support.hpp"

using qs::sandbox::Launcher;
using qs::sandbox::LaunchPlan;
using qs::sandbox::LaunchRequest;
using qs::sandbox::Sandbox;
using qs::sandbox::SandboxSurface;

namespace {
bool isAlive(qint64 pid) {
	return kill(static_cast<pid_t>(pid), 0) == 0; // NOLINT(misc-include-cleaner)
}
} // namespace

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
	context->setContextProperty("testFiles", QVariantList());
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

// These are started by the tests that use them.
void TestSandbox::cleanup() {
	for (const auto* name: {"relay", "net", "fields"}) {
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

// As by what the item is in, for a drag of its own.
void TestSandbox::pressTakenAway() {
	auto* item = qobject_cast<QQuickItem*>(this->surface);
	const auto at = QPoint(20 + 10, 30 + 15);
	this->recorder.clear();

	const auto press = [&, this] {
		QTest::mousePress(this->window, Qt::LeftButton, {}, at);
		QTRY_VERIFY(this->recorder.last("pressed").value("pressed").toBool());
		this->recorder.clear();
	};

	// Each time another click still is one.
	const auto isNoClick = [&, this] {
		// It leaves. If it is still above the item, it can be there again at once.
		QTRY_VERIFY(this->recorder.count("hover") > 0);
		QTest::mouseRelease(this->window, Qt::LeftButton, {}, at);
		item->setVisible(true);
		QCOMPARE(this->probe("echo here"), "here\n");
		QCOMPARE(this->recorder.count("clicked"), 0);
		QTest::mouseMove(this->window, QPoint(5, 5));
		QTest::mouseClick(this->window, Qt::LeftButton, {}, at);
		QTRY_COMPARE(this->recorder.count("clicked"), 1);
		QTRY_VERIFY(!this->recorder.last("pressed").value("pressed").toBool());
		this->recorder.clear();
	};

	press();
	item->ungrabMouse();
	isNoClick();

	press();
	item->setVisible(false);
	isNoClick();

	// What hears of the focus can give the item another window, which was not pressed.
	item->setFocus(false);
	const auto connection =
	    QObject::connect(item, &QQuickItem::activeFocusChanged, item, [item](bool active) {
		    if (active) item->setProperty("name", "second");
	    });
	QTest::mouseClick(this->window, Qt::LeftButton, {}, at);
	QObject::disconnect(connection);
	item->setProperty("name", "main");
	QCOMPARE(this->probe("echo here"), "here\n");
	QCOMPARE(this->recorder.count("clicked"), 0);
	QCOMPARE(this->recorder.count("pressed"), 0);

	// A finger is not above it once it is lifted.
	// NOLINTNEXTLINE(misc-include-cleaner)
	const std::unique_ptr<QPointingDevice> finger(QTest::createTouchDevice());
	QTest::mouseMove(this->window, QPoint(5, 5));
	this->recorder.clear();
	QTest::touchEvent(this->window, finger.get()).press(1, at);
	QTest::touchEvent(this->window, finger.get()).release(1, at);
	QTRY_COMPARE(this->recorder.count("clicked"), 1);
	QTRY_VERIFY(!this->recorder.last("hover").value("inside").toBool());
}

void TestSandbox::hiddenSurface() {
	auto* item = qobject_cast<QQuickItem*>(this->surface);
	const auto isActive = [this] { return this->recorder.last("focus").value("active").toBool(); };
	const auto wasActive = item->hasActiveFocus();
	this->recorder.clear();
	item->setFocus(false);
	// The worker hears nothing of a change that is undone at once.
	QTRY_COMPARE(this->recorder.count("focus"), wasActive ? 1 : 0);
	this->recorder.clear();
	item->forceActiveFocus();
	QTRY_VERIFY(isActive());

	// Qt leaves the focus with an item that cannot be seen.
	item->setVisible(false);
	QTRY_VERIFY(!isActive());
	item->forceActiveFocus();
	QTest::keyClick(this->window, Qt::Key_A);

	// The shell's, as the press was.
	QKeyEvent release(QEvent::KeyRelease, Qt::Key_A, Qt::NoModifier, "a");
	QCoreApplication::sendEvent(item, &release);
	QVERIFY(!release.isAccepted());

	item->setVisible(true);
	QTRY_VERIFY(isActive());
	QCOMPARE(this->recorder.count("focus"), 3);
	QTest::keyClick(this->window, Qt::Key_B);
	QTRY_COMPARE(this->recorder.last("key").value("text").toString(), "b");
	QCOMPARE(this->recorder.count("key"), 1);

	// Its menu goes with it.
	const auto hasMenu = [item] {
		return std::ranges::any_of(item->findChildren<QObject*>(), [](const QObject* child) {
			return child->inherits("ProxyPopupWindow");
		});
	};

	QTest::mousePress(this->window, Qt::MiddleButton, {}, QPoint(20 + 10, 30 + 15));
	QTRY_VERIFY(hasMenu());
	QTest::mouseRelease(this->window, Qt::MiddleButton, {}, QPoint(20 + 10, 30 + 15));
	item->setVisible(false);
	QTRY_VERIFY(!hasMenu());
	item->setVisible(true);

	// Out of sight it has no say over the size of a window that another item shows.
	auto* second = this->window->findChild<QObject*>("second");
	item->setSize(QSizeF(200, 90));
	item->setProperty("fill", true);
	second->setProperty("width", 100);
	second->setProperty("height", 60);
	second->setProperty("fill", true);
	second->setProperty("name", "main");
	QTRY_COMPARE(second->property("surfaceSize").toSize(), QSize(100, 60));
	item->setSize(QSizeF(210, 90));
	QTRY_COMPARE(second->property("surfaceSize").toSize(), QSize(210, 90));
	item->setVisible(false);
	QTRY_COMPARE(second->property("surfaceSize").toSize(), QSize(100, 60));
	item->setSize(QSizeF(220, 90));
	QCOMPARE(this->probe("echo here"), "here\n");
	QCOMPARE(second->property("surfaceSize").toSize(), QSize(100, 60));
	item->setVisible(true);
	QTRY_COMPARE(second->property("surfaceSize").toSize(), QSize(220, 90));

	// Nor when the other takes the size as it is.
	second->setProperty("fill", false);
	second->setProperty("width", QVariant());
	second->setProperty("height", QVariant());
	item->setVisible(false);
	QTRY_COMPARE(second->property("surfaceSize").toSize().height(), 80);
	item->setSize(QSizeF(230, 90));
	QCOMPARE(this->probe("echo here"), "here\n");
	QCOMPARE(second->property("surfaceSize").toSize().height(), 80);
	item->setVisible(true);
	QTRY_COMPARE(second->property("surfaceSize").toSize(), QSize(230, 90));

	// Also if that one comes to show it only then.
	second->setProperty("name", "second");
	item->setVisible(false);
	second->setProperty("name", "main");
	QTRY_COMPARE(second->property("surfaceSize").toSize().height(), 80);
	item->setVisible(true);
	second->setProperty("name", "second");
	item->setProperty("fill", false);
	item->resetWidth();
	item->resetHeight();
	QTRY_COMPARE(item->property("surfaceSize").toSize().height(), 80);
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

	// It closes with the window, and what hears of that can give the item none at all, or the same.
	auto* item = this->surface;

	for (const auto* name: {"", "main"}) {
		QTest::mousePress(this->window, Qt::MiddleButton, {}, at);
		QTRY_VERIFY(popup() != nullptr);
		auto* content = popup()->findChild<SandboxSurface*>("content");
		QTRY_VERIFY(content->isMapped());
		QTest::mouseRelease(this->window, Qt::MiddleButton, {}, at);
		const auto rename = [item, name] { item->setProperty("name", name); };
		QObject::connect(content, &SandboxSurface::mappedChanged, item, rename);
		item->setProperty("name", "second");
		QCOMPARE(item->property("name").toString(), name);
		QCOMPARE(item->property("surfaceSize").toSize().height(), *name == '\0' ? 0 : 80);
		item->setProperty("name", "main");
		QTRY_VERIFY(popup() == nullptr && item->property("mapped").toBool());
	}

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

// The worker's two text fields are one above the other, 20 high each.
void TestSandbox::copyAndPaste() {
	auto* fields = this->window->findChild<QObject*>("fields");
	auto events = Recorder();
	QCOMPARE(startWorker(fields, events), "");
	auto* surface = this->window->findChild<QObject*>("fieldsSurface");
	QTRY_VERIFY(surface->property("mapped").toBool());
	const auto copied = [&] { return fields->property("copied").toStringList(); };

	// By itself, before it was given any input. This would arrive before the copy below.
	ask(fields, events, "copy", {{"text", "not asked for"}}, "copied");

	QTest::mouseClick(this->window, Qt::LeftButton, {}, QPoint(20 + 10, 130 + 10));
	QTRY_VERIFY(surface->property("activeFocus").toBool());
	QTest::keyClick(this->window, Qt::Key_A, Qt::ControlModifier);
	QTest::keyClick(this->window, Qt::Key_C, Qt::ControlModifier);
	QTRY_COMPARE(copied(), QStringList("first field"));

	// Into its other field, whether or not the shell put it on the clipboard yet.
	QTest::mouseClick(this->window, Qt::LeftButton, {}, QPoint(20 + 10, 130 + 30));
	QTest::keyClick(this->window, Qt::Key_V, Qt::ControlModifier);
	QTRY_COMPARE(events.last("second").value("text").toString(), "first field");

	// A copy button does it on the release of the mouse.
	ask(fields, events, "copyOnClick", {{"text", "from a button"}}, "ready");
	QTest::mouseClick(this->window, Qt::LeftButton, {}, QPoint(20 + 10, 130 + 50));
	QTRY_COMPARE(copied(), QStringList({"first field", "from a button"}));

	// What the user copied elsewhere since comes before the worker's own copy.
	QGuiApplication::clipboard()->setText("copied elsewhere");
	const auto clear = qScopeGuard([] { QGuiApplication::clipboard()->clear(); });
	QTest::mouseClick(this->window, Qt::LeftButton, {}, QPoint(20 + 10, 130 + 30));
	QTest::keyClick(this->window, Qt::Key_A, Qt::ControlModifier);
	QTest::keyClick(this->window, Qt::Key_V, Qt::ControlModifier);
	QTRY_COMPARE(events.last("second").value("text").toString(), "copied elsewhere");
}

void TestSandbox::pasteOnlyOnKey() {
	auto* fields = this->window->findChild<QObject*>("fields");
	auto events = Recorder();
	QCOMPARE(startWorker(fields, events), "");
	QTRY_VERIFY(this->window->findChild<QObject*>("fieldsSurface")->property("mapped").toBool());
	const auto clear = qScopeGuard([] { QGuiApplication::clipboard()->clear(); });

	const auto seen = [&] {
		return ask(fields, events, "read", {}, "clipboard").value("text").toString();
	};

	QGuiApplication::clipboard()->setText("the user's");
	QTest::mouseClick(this->window, Qt::LeftButton, {}, QPoint(20 + 10, 130 + 30));
	QTest::keyClick(this->window, Qt::Key_V);
	QTRY_COMPARE(events.last("second").value("text").toString(), "v");
	QCOMPARE(seen(), "");

	auto text = QStringLiteral("v");

	for (const auto& [key, modifiers]:
	     {
	         std::pair(Qt::Key_V, Qt::KeyboardModifiers(Qt::ControlModifier)),
	         std::pair(Qt::Key_Insert, Qt::KeyboardModifiers(Qt::ShiftModifier)),
	     })
	{
		text += "the user's";
		QTest::keyClick(this->window, key, modifiers);
		QTRY_COMPARE(events.last("second").value("text").toString(), text);
	}

	// Gone a moment later.
	QTRY_COMPARE_WITH_TIMEOUT(seen(), "", 10000);
}

void TestSandbox::pasteAfterImage() {
	auto* fields = this->window->findChild<QObject*>("fields");
	auto events = Recorder();
	QCOMPARE(startWorker(fields, events), "");
	QTRY_VERIFY(this->window->findChild<QObject*>("fieldsSurface")->property("mapped").toBool());
	auto* clipboard = QGuiApplication::clipboard();
	const auto clear = qScopeGuard([&] { clipboard->clear(); });

	// An image the user copied after the worker's text is not that text.
	ask(fields, events, "copyOnClick", {{"text", "from before"}}, "ready");
	QTest::mouseClick(this->window, Qt::LeftButton, {}, QPoint(20 + 10, 130 + 50));
	QTRY_VERIFY(fields->property("copied").toStringList().contains("from before"));
	auto image = QImage(4, 4, QImage::Format_RGB32);
	image.fill(Qt::red);
	clipboard->setImage(image);
	QTest::mouseClick(this->window, Qt::LeftButton, {}, QPoint(20 + 10, 130 + 30));
	QTest::keyClick(this->window, Qt::Key_V, Qt::ControlModifier);
	QTest::keyClick(this->window, Qt::Key_X);
	QTRY_COMPARE(events.last("second").value("text").toString(), "x");
}

void TestSandbox::devices() {
	const auto restart = [this](const QStringList& devices) {
		this->sandbox->setProperty("running", false);
		this->sandbox->setProperty("devicePaths", devices);
		return startWorker(this->sandbox, this->recorder);
	};

	const auto restore = qScopeGuard([&] { restart({}); });

	for (const auto* path: {"/dev/null", "/dev/video", "/dev/video0/../mem", "/dev/video0\n"}) {
		QCOMPARE(restart({path}), QString("not a camera device: ") + path);
	}

	// No such camera, which one that was unplugged is too.
	QCOMPARE(restart({"/dev/video9999"}), "");

	const auto cameras = QDir("/dev").entryList({"video*"}, QDir::Files | QDir::System);
	if (cameras.isEmpty()) QSKIP("No camera here.");
	const auto camera = "/dev/" + cameras.first();
	const auto script = QString("ls /dev | grep -c video; : <> %1 && echo opened").arg(camera);
	QCOMPARE(this->probe(script), "0\n");
	QCOMPARE(restart({camera}), "");
	QCOMPARE(this->probe(script), "1\nopened\n");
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

// Over what one message can be, the one who waits hears of it.
void TestSandbox::largeMessages() {
	const auto call = [this](const QString& name, const QJsonValue& args) {
		return ask(this->sandbox, this->recorder, "call", {{"name", name}, {"args", args}}, "called");
	};

	QVERIFY(call("large", {}).value("error").toString().contains("too long"));
	QCOMPARE(call("echo", "x").value("result").toString(), "x");

	const auto context = this->sandbox->property("context");
	const auto restore = qScopeGuard([&] {
		this->sandbox->setProperty("running", false);
		this->sandbox->setProperty("context", context);
		startWorker(this->sandbox, this->recorder);
	});

	this->sandbox->setProperty("running", false);
	this->sandbox->setProperty("context", QJsonObject({{"text", QString(5000000, 'x')}}));
	QVERIFY(startWorker(this->sandbox, this->recorder).contains("too large"));
}

// The answer to a request of the worker before is not for the new one, which asks with the same id
// as soon as it loads.
void TestSandbox::restartInHandler() {
	using qs::sandbox::SandboxRequest;
	auto* relay = this->window->findChild<QObject*>("relay");
	auto* sandbox = qobject_cast<Sandbox*>(relay);
	QVERIFY(sandbox);
	const auto restore = qScopeGuard([&] { relay->setProperty("context", QJsonObject()); });
	relay->setProperty("context", QJsonObject({{"asks", true}}));

	const auto restart = [&] {
		relay->setProperty("running", false);
		relay->setProperty("running", true);
	};

	// While it is asked, and while others hear of the answer.
	for (const auto answered: {false, true}) {
		auto restarts = 0;
		auto events = Recorder();
		const QObject handler;

		QObject::connect(sandbox, &Sandbox::request, &handler, [&](SandboxRequest* request) {
			if (restarts != 0) return;
			restarts++;

			if (answered) {
				QObject::connect(request, &SandboxRequest::pendingChanged, &handler, restart);
			} else {
				restart();
			}

			request->reply("late");
		});

		QCOMPARE(startWorker(relay, events), "");
		QTRY_COMPARE(events.count("called"), 1);
		QCOMPARE(restarts, 1);
		QCOMPARE(events.last("called").value("error").toString(), "not handled");
		relay->setProperty("running", false);
	}
}

// Who hears that it starts can stop it, or start it over, and no other worker is left behind.
void TestSandbox::stopWhileStarting() {
	auto* relay = this->window->findChild<QObject*>("relay");
	auto* sandbox = qobject_cast<Sandbox*>(relay);
	QVERIFY(sandbox);
	const auto entry = relay->property("entry");
	const auto restore = qScopeGuard([&] { relay->setProperty("entry", entry); });

	for (const auto again: {false, true}) {
		auto events = Recorder();
		relay->setProperty("entry", "/nowhere/shell.qml");
		QVERIFY(!startWorker(relay, events).isEmpty());
		relay->setProperty("entry", entry);

		auto stops = 0;
		qint64 first = 0;
		const QObject handler;
		QObject::connect(sandbox, &Sandbox::errorChanged, &handler, [&] {
			if (stops++ != 0) return;
			first = sandbox->processId();
			relay->setProperty("running", false);
			if (again) relay->setProperty("running", true);
		});

		relay->setProperty("running", true);
		QCOMPARE(stops, 1);
		QCOMPARE(sandbox->isRunning(), again);
		QVERIFY(first > 0);
		QVERIFY(first != sandbox->processId());
		QTRY_VERIFY(!isAlive(first));
		QVERIFY(sandbox->findChildren<QProcess*>().size() == (again ? 1 : 0));

		if (again) QCOMPARE(startWorker(relay, events), "");
		relay->setProperty("running", false);
	}
}

// Who starts a worker again as it ends has heard the last of the one before by then.
void TestSandbox::endBeforeStart() {
	auto* relay = this->window->findChild<QObject*>("relay");
	auto* sandbox = qobject_cast<Sandbox*>(relay);
	QVERIFY(sandbox);
	auto events = Recorder();
	QCOMPARE(startWorker(relay, events), "");
	QStringList heard;

	const QObject listener;
	QObject::connect(sandbox, &Sandbox::runningChanged, &listener, [&] {
		heard.append(sandbox->isRunning() ? "running" : "stopped");
		if (!sandbox->isRunning()) relay->setProperty("running", true);
	});
	QObject::connect(sandbox, &Sandbox::exited, &listener, [&] { heard.append("exited"); });

	kill(static_cast<pid_t>(sandbox->processId()), SIGKILL); // NOLINT(misc-include-cleaner)
	QTRY_COMPARE(heard, QStringList({"stopped", "exited", "running"}));
	QTRY_VERIFY(relay->property("ready").toBool());
}

void TestSandbox::failedFork() {
	if (geteuid() == 0) QSKIP("root has no limit on processes");
	auto* relay = this->window->findChild<QObject*>("relay");
	QVERIFY(relay);

	rlimit before {};
	QCOMPARE(getrlimit(RLIMIT_NPROC, &before), 0);
	const rlimit none = {.rlim_cur = 0, .rlim_max = before.rlim_max};
	QCOMPARE(setrlimit(RLIMIT_NPROC, &none), 0);
	const QSignalSpy processIds(qobject_cast<Sandbox*>(relay), &Sandbox::processIdChanged);
	relay->setProperty("running", true);
	QCOMPARE(setrlimit(RLIMIT_NPROC, &before), 0);
	QCOMPARE(processIds.count(), 0);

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
	     + line("io_uring", EPERM) + line("ptrace", EPERM) + line("fanotify", EPERM)
	     + line("aio", EPERM) + line("locked memory", ENOMEM) + line("tiocsti", EPERM)
	     + line("unix", EAFNOSUPPORT) + "linger: ignored\n" + line("datagram pair", EAFNOSUPPORT)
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

	QCOMPARE(this->probe("ulimit -Hn"), "512\n");
	QCOMPARE(this->probe("awk '/pending signals/ && $5 > 1024' /proc/self/limits"), "");
	// It limited itself with the one it was started with, which Ubuntu's AppArmor takes away.
	if (!this->probe("cat /proc/self/attr/current 2>&1").contains("unpriv_bwrap")) {
		QCOMPARE(this->probe("cat /proc/sys/user/max_inotify_instances"), "32\n");
		QCOMPARE(this->probe("cat /proc/sys/user/max_inotify_watches"), "2048\n");
	}

	QCOMPARE(this->probe("grep -h '^Cap[IPEA]' /proc/$PPID/status | grep -v '\\s0*$'"), "");

	// The copy that follows the host's.
	const auto zone = QFileInfo("/etc/localtime");
	const auto ofWorker = this->probe("readlink -f /etc/localtime");
	if (zone.isSymLink()) QCOMPARE(ofWorker, zone.canonicalFilePath() + '\n');

	// Mounted at /app, and not at their own path.
	QCOMPARE(this->probe("ls /app"), "fields.qml\nnet.qml\nrelay.qml\nshell.qml\n");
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

void TestSandbox::memoryForWatches() {
	// As many watches as Linux allows with 64, 16 and 2 GB, and none if that isn't known.
	QCOMPARE(Launcher::mostMemory(1024, 14446525), 1024);
	QCOMPARE(Launcher::mostMemory(1024, 3500000), 373);
	QCOMPARE(Launcher::mostMemory(256, 3500000), 256);
	QCOMPARE(Launcher::mostMemory(0, 3500000), 373);
	QCOMPARE(Launcher::mostMemory(1024, 440000), 96);
	QCOMPARE(Launcher::mostMemory(0, 0), 0);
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

// What a worker could have left in its folders for the next one to run.
void TestSandbox::writtenByWorker() {
	const auto base = QFileInfo(this->hostDir.path()).canonicalFilePath() + "/written";
	const auto kept = base + "/kept";
	QVERIFY(QDir().mkpath(kept + "/own") && QDir().mkpath(base + "/other"));

	LaunchRequest request;
	request.entry = SANDBOX_TEST_DATA "/worker/shell.qml";
	request.home = kept;
	LaunchPlan plan;
	QString error;

	const auto makePlan = [&] {
		plan = {};
		error.clear();
		return Launcher::plan(request, plan, error);
	};

	const auto has = [&](const QString& arguments) {
		return plan.arguments.join(' ').contains(arguments);
	};

	// What is read only is that by its name in the home too, and nothing in it can be run.
	request.readPaths = {kept + "/own"};
	request.mounts = {{.source = kept + "/own", .target = "/shown/own"}};
	QVERIFY2(makePlan(), qPrintable(error));
	const auto inHome = QDir::homePath() + "/own";
	QVERIFY(has(QString("--ro-bind %1 %2").arg(kept + "/own", inHome)));

	for (const auto& path: {kept + "/own", inHome, QStringLiteral("/shown/own")}) {
		QVERIFY2(plan.dataPaths.contains(path), qPrintable(path));
	}

	QVERIFY(!plan.dataPaths.contains("/usr"));
	request.readPaths.clear();
	request.mounts.clear();

	// Libraries are loaded before the worker is confined.
	const auto had = qgetenv("LD_LIBRARY_PATH");
	const auto restore = qScopeGuard([&] {
		if (had.isEmpty()) qunsetenv("LD_LIBRARY_PATH");
		else qputenv("LD_LIBRARY_PATH", had);
	});

	const auto inUserHome = QDir::homePath() + "/libraries";
	QVERIFY(QDir().mkpath(inUserHome));
	QVERIFY(QFile::link("/usr/share", QDir::homePath() + "/linked"));

	const QList<QString> given = {
	    inUserHome,
	    "/usr/lib/",
	    "relative",
	    "",
	    base + "/other",
	    QDir::homePath() + "/linked",
	    "/usr/lib",
	};

	qputenv("LD_LIBRARY_PATH", given.join(':').toUtf8());
	QVERIFY2(makePlan(), qPrintable(error));
	QVERIFY2(
	    has("--setenv LD_LIBRARY_PATH /usr/lib:/usr/share:/usr/lib "),
	    qPrintable(plan.arguments.join(' '))
	);

	// One that is shown by a link, in place of what is there.
	QVERIFY(QDir().mkpath(QDir::homePath() + "/versions/1"));
	const auto current = QDir::homePath() + "/current";
	QVERIFY(QFile::link("versions/1", current));
	qputenv("LD_LIBRARY_PATH", current.toUtf8());
	request.readPaths = {current};
	QVERIFY2(makePlan(), qPrintable(error));
	QVERIFY(has("--setenv LD_LIBRARY_PATH " + current + ' '));

	// What was asked for at that place stays there.
	const auto project = QDir::homePath() + "/project";
	QVERIFY(QDir().mkpath(project + "/settings") && QDir().mkpath(kept + "/project/settings"));
	request.readPaths = {project, kept + "/project/settings"};
	QVERIFY2(makePlan(), qPrintable(error));
	QVERIFY(!has(QString("--ro-bind %1/project/settings %2/settings").arg(kept, project)));

	const QString theme = "/.local/share/icons/theme";
	QVERIFY(QDir().mkpath(QDir::homePath() + theme) && QDir().mkpath(kept + theme));
	request.readPaths = {kept + theme};
	QVERIFY2(makePlan(), qPrintable(error));
	QVERIFY(!has(QString("--ro-bind %1 %2").arg(kept + theme, QDir::homePath() + theme)));
	request.readPaths.clear();

	// The worker's own would be loaded if it put a link where the shell's is shown.
	const auto library = plan.arguments.at(plan.arguments.lastIndexOf("--") + 2);
	const auto folder = QFileInfo(library).absolutePath();
	const auto home = qgetenv("HOME");
	qputenv("HOME", QFileInfo(folder).absolutePath().toUtf8());
	const auto starts = makePlan();
	QVERIFY(QFile::link(base + "/other", kept + '/' + QFileInfo(folder).fileName()));
	const auto startsAgain = makePlan();
	qputenv("HOME", home);
	QVERIFY(starts && !startsAgain);
	QVERIFY2(error.contains("needs to start"), qPrintable(error));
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

// Nothing of the worker before still writes there when the next one starts.
void TestSandbox::sharedHome() {
	QVERIFY(QDir(this->hostDir.path()).mkdir("shared-home"));
	auto* sandbox = qobject_cast<Sandbox*>(this->sandbox);
	QVERIFY(sandbox);

	const auto restore = qScopeGuard([&] {
		this->sandbox->setProperty("running", false);
		this->sandbox->setProperty("home", "");
		startWorker(this->sandbox, this->recorder);
	});

	this->sandbox->setProperty("running", false);
	this->sandbox->setProperty("home", this->hostDir.filePath("shared-home"));
	QCOMPARE(startWorker(this->sandbox, this->recorder), "");

	const auto before = sandbox->processId();
	QFile children(QString("/proc/%1/task/%1/children").arg(before));
	QVERIFY(children.open(QFile::ReadOnly));
	const auto inside = children.readAll().trimmed().toLongLong();
	QVERIFY(inside > 1 && isAlive(inside));

	auto early = false;
	const QObject listener;
	QList<bool> running;
	QList<bool> hasProcess;
	QObject::connect(sandbox, &Sandbox::runningChanged, &listener, [&] {
		running.append(sandbox->isRunning());
	});
	QObject::connect(sandbox, &Sandbox::processIdChanged, &listener, [&] {
		hasProcess.append(sandbox->processId() != 0);
		early = early || (sandbox->processId() != 0 && (isAlive(before) || isAlive(inside)));
	});

	this->sandbox->setProperty("running", false);
	this->sandbox->setProperty("running", true);
	QVERIFY(this->sandbox->property("running").toBool());
	QCOMPARE(sandbox->processId(), 0);
	// Sent in the meantime, it reaches the one that starts.
	this->recorder.clear();
	sendTo(this->sandbox, "call", {{"name", "echo"}, {"args", "kept"}});
	QTRY_COMPARE_WITH_TIMEOUT(this->recorder.count("called"), 1, 30000);
	QCOMPARE(this->recorder.last("called").value("result").toString(), "kept");
	QVERIFY(!early);
	QCOMPARE(running, QList<bool>({false, true}));
	QCOMPARE(hasProcess, QList<bool>({false, true}));
}

// The worker can read all of the folder its entry is in, without that being asked for.
void TestSandbox::folderOfEntry() {
	auto* relay = this->window->findChild<QObject*>("relay");
	auto* sandbox = qobject_cast<Sandbox*>(relay);
	QVERIFY(sandbox);
	const auto folder = this->hostDir.filePath("plugin");
	QVERIFY(QDir().mkpath(folder + "/data"));
	const auto entry = relay->property("entry");
	QVERIFY(QFile::copy(SANDBOX_TEST_DATA "/worker/relay.qml", folder + "/relay.qml"));

	const auto restore = qScopeGuard([&] {
		relay->setProperty("running", false);
		relay->setProperty("entry", entry);
		relay->setProperty("writePaths", QStringList());
	});

	auto events = Recorder();
	relay->setProperty("writePaths", QStringList({folder + "/data"}));
	QCOMPARE(startWorker(relay, events), "");
	relay->setProperty("running", false);
	relay->setProperty("writePaths", QStringList());
	relay->setProperty("entry", folder + "/relay.qml");
	relay->setProperty("running", true);
	QVERIFY(sandbox->isRunning());
	QCOMPARE(sandbox->processId(), 0);
	QCOMPARE(startWorker(relay, events), "");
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

	// Not in the directory that the shell was started in.
	QCOMPARE(run({"pwd"}).value("stdout").toString(), "/\n");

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

// More than the shell takes in one message, or in messages in one second.
void TestSandbox::largeInput() {
	auto* relay = this->window->findChild<QObject*>("relay");
	QVERIFY(relay);
	auto events = Recorder();
	QCOMPARE(startWorker(relay, events), "");
	const auto count = shell("wc -c");

	auto extra = QJsonObject({{"input", "0123456789"}, {"pieces", 10000}});
	auto result = runProcess(relay, events, count, extra);
	QCOMPARE(result.value("stdout").toString().trimmed(), "100000");

	extra = QJsonObject({{"input", QString(50000, 'x')}, {"pieces", 100}});
	result = runProcess(relay, events, count, extra);
	QCOMPARE(result.value("stdout").toString().trimmed(), "5000000");

	// One that reads none of it runs on.
	result = runProcess(relay, events, shell("exec <&-; sleep 0.5; echo done"), extra);
	QCOMPARE(result.value("stdout").toString(), "done\n");
	QVERIFY(relay->property("running").toBool());
}

// What is written to a program that takes no input is not kept. The worker has 256 MB.
void TestSandbox::inputIsOver() {
	auto* relay = this->window->findChild<QObject*>("relay");
	QVERIFY(relay);
	auto events = Recorder();
	QCOMPARE(startWorker(relay, events), "");
	const auto ready = this->hostDir.filePath("input-closed");

	const auto feed = [&](int megabytes) {
		ask(relay, events, "feed", {{"tag", "run"}, {"megabytes", megabytes}}, "fed");
	};

	// host.qml gives the first one none, and the second closes it.
	for (const auto& command:
	     {QJsonArray({"env", "-", "sleep", "30"}),
	      shell("exec <&-; touch " + ready + "; exec sleep 30")})
	{
		const auto run =
		    QJsonObject({{"tag", "run"}, {"command", command}, {"input", "x"}, {"keepOpen", true}});
		ask(relay, events, "run", run, "started");
		if (command.first() == "sh") QTRY_VERIFY(QFile::exists(ready));
		feed(1);
		QTest::qWait(500);
		for (auto i = 0; i < 8; i++) feed(50);
		QVERIFY(relay->property("running").toBool());
		ask(relay, events, "stop", {{"tag", "run"}}, "exited");
	}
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

// A terminal that shows the shell's log does nothing a worker tells it to, and no worker fills
// the log.
void TestSandbox::workerOutput() {
	static QStringList logged;
	static QtMessageHandler before = nullptr;
	auto* relay = this->window->findChild<QObject*>("relay");
	QVERIFY(relay);
	auto events = Recorder();
	QCOMPARE(startWorker(relay, events), "");

	logged.clear();
	before = qInstallMessageHandler([](QtMsgType, const QMessageLogContext&, const QString& text) {
		logged.append(text);
	});
	const auto restore = qScopeGuard([] { qInstallMessageHandler(before); });

	ask(relay, events, "print", {{"text", "\x1b[31mred"}, {"times", 1}}, "printed");
	QTRY_VERIFY(logged.join('\n').contains("\\x1b[31mred"));
	QVERIFY(!logged.join('\n').contains('\x1b'));

	const auto line = QString(100, 'x');
	ask(relay, events, "print", {{"text", line}, {"times", 20000}}, "printed");
	QTRY_COMPARE(logged.filter("output dropped").size(), 1);
	QVERIFY(logged.filter(line).size() < 6000);
	QVERIFY(relay->property("running").toBool());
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

	// The next in line has it once the first is gone.
	IpcRemoteTargets::remove(&first);
	IpcRemoteTargets::call("shared", "any", {});
	QCOMPARE(secondCalls, 1);

	// That one was there before for another name gives it no claim to this one.
	auto own = shared;
	own.name = "own";
	IpcRemoteTargets::remove(&second);
	IpcRemoteTargets::set(&first, {own}, [&](auto&&...) { firstCalls++; });
	IpcRemoteTargets::set(&second, {shared}, [&](auto&&...) { secondCalls++; });
	IpcRemoteTargets::set(&first, {own, shared}, [&](auto&&...) { firstCalls++; });
	IpcRemoteTargets::call("shared", "any", {});
	QCOMPARE(firstCalls, 1);
	QCOMPARE(secondCalls, 2);

	// Nor does it keep one that it gave up.
	IpcRemoteTargets::set(&second, {own}, [&](auto&&...) { secondCalls++; });
	IpcRemoteTargets::call("shared", "any", {});
	QCOMPARE(firstCalls, 2);
	QCOMPARE(secondCalls, 2);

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
	QTRY_COMPARE(relay->property("trackedPrograms").toInt(), 1);
	QTRY_COMPARE(alive(), 0);
	QTRY_COMPARE(relay->property("trackedPrograms").toInt(), 0);

	// They count towards the limit on running processes.
	for (auto i = 0; i < 70; i++) detach("tracked");
	QTRY_COMPARE_WITH_TIMEOUT(started().size(), 1 + 64, 10000);
	ask(relay, events, "run", {{"tag", "run"}, {"command", QJsonArray({"echo", "more"})}}, "stopped");
	QCOMPARE(events.count("started"), 0);
	QCOMPARE(alive(), 64);

	// One that is started again as soon as the last of them is gone.
	auto* sandbox = qobject_cast<Sandbox*>(relay);
	QVERIFY(sandbox);
	const auto again = QObject::connect(sandbox, &Sandbox::trackedProgramsChanged, this, [&] {
		if (sandbox->trackedPrograms() == 0) relay->setProperty("running", true);
	});
	relay->setProperty("running", false);
	QObject::disconnect(again);
	QTRY_COMPARE(alive(), 0);
	QCOMPARE(started().size(), 1 + 64);
	QTRY_VERIFY(relay->property("ready").toBool());
	relay->setProperty("running", false);
	QVERIFY(!relay->property("ready").toBool());

	// One that is stopped as soon as the first of them is there.
	QCOMPARE(startWorker(relay, events), "");
	const auto stop = QObject::connect(sandbox, &Sandbox::trackedProgramsChanged, this, [&] {
		if (sandbox->trackedPrograms() == 1) relay->setProperty("running", false);
	});
	detach("tracked");
	QTRY_VERIFY(!relay->property("running").toBool());
	QObject::disconnect(stop);
	QCOMPARE(relay->property("trackedPrograms").toInt(), 0);
	QTRY_COMPARE(alive(), 0);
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
	    runProcess(relay, events, shell("head " + secret + " 2>&1; echo \"[$RELAY]\"; exit 4"));
	QVERIFY(inside.value("stdout").toString().contains("No such file"));
	QVERIFY(inside.value("stdout").toString().endsWith("[]\n"));
	QCOMPARE(inside.value("exitCode").toInt(), 4);

	// Detached ones stay in the sandbox too.
	const auto outside = this->hostDir.filePath("detached.txt");
	const auto script = QString("echo done > %1; echo done > /tmp/detached.txt").arg(outside);
	sendTo(relay, "detach", {{"command", shell(script)}});
	const auto* wait =
	    "for i in $(seq 100); do [ -s /tmp/detached.txt ] && break; sleep 0.05; done; ";
	QCOMPARE(output(shell(QString(wait) + "head /tmp/detached.txt")), "done\n");
	QVERIFY(!QFile::exists(outside));
}

// What a script in the sandbox starts by the name of a host program is the shell's to run.
void TestSandbox::hostProgramsInScripts() {
	auto* relay = this->window->findChild<QObject*>("relay");
	QVERIFY(relay);
	auto events = Recorder();
	relay->setProperty("hostPrograms", QStringList({"cat", "sh", "not-installed"}));
	QCOMPARE(startWorker(relay, events), "");

	const auto script = [&](const QString& text) {
		return runProcess(relay, events, {"bash", "-c", text}).value("stdout").toString();
	};

	const auto secret = this->hostDir.filePath("secret.txt");
	QCOMPARE(script("x=$(cat " + secret + "); echo \"<$x>\""), "<host secret>\n");
	QCOMPARE(script("printf 'a b' | cat | tr a-z A-Z"), "A B");
	QCOMPARE(script("sh -c 'echo out; echo err >&2; exit 7' 2>/dev/null; echo $?"), "out\n7\n");
	QCOMPARE(script("command -v cat"), "/dux-programs/cat\n");
	QCOMPARE(script("command -v not-installed || echo none"), "none\n");

	// Its own files stay its own: what it names is what the shell has there.
	QVERIFY(script("own=$(mktemp); echo mine > $own; cat $own 2>&1").contains("No such file"));

	// Without the script's environment, its terminal session or an input.
	QCOMPARE(script("env -i PATH=\"$PATH\" setsid -w cat " + secret + " <&-"), "host secret");

	// host.qml gives `cat -` no input, so what is left stays with the script.
	QCOMPARE(script("printf '1\n2\n' | while read x; do cat -; echo $x; done"), "1\n2\n");

	// One that the shell refuses says so.
	const auto refused = runProcess(relay, events, {"bash", "-c", "cat refused; echo $?"});
	QCOMPARE(refused.value("stdout").toString(), "126\n");
	QCOMPARE(refused.value("stderr").toString(), "not handled\n");

	// The pipes of a call can be anything, and the worker waits for none of them.
	const auto* call = "cd /run/sandbox/programs; mkdir call.abcdef; "
	                   "mkfifo call.abcdef/request call.abcdef/in call.abcdef/out; "
	                   "echo call.abcdef > calls; ";
	QCOMPARE(script(call + QString("cat ") + secret), "host secret");

	// The program goes when what the script started is stopped, even if it reads no input.
	for (const auto* signal: {"TERM", "INT", "HUP"}) {
		const auto pid = this->hostDir.filePath(signal);
		const auto text = QString("timeout -s %1 1 sh -c 'echo $$ > %2; exec sleep 30' < /dev/zero");
		script(text.arg(signal, pid));
		QFile file(pid);
		QVERIFY(file.open(QFile::ReadOnly));
		const auto started = file.readAll().trimmed().toInt();
		QVERIFY(started > 0);
		QTRY_VERIFY(!isAlive(started));
	}
}

// Much more than any pipe or buffer on the way holds, with a slow reader at either end.
void TestSandbox::hostProgramPipes() {
	auto* relay = this->window->findChild<QObject*>("relay");
	QVERIFY(relay);
	auto events = Recorder();
	relay->setProperty("hostPrograms", QStringList({"sh"}));
	QCOMPARE(startWorker(relay, events), "");

	const auto script = [&](const QString& text) {
		return runProcess(relay, events, {"bash", "-c", text}).value("stdout").toString().trimmed();
	};

	QCOMPARE(script("sh -c 'head -c 20000000 /dev/zero' | (sleep 3; wc -c)"), "20000000");
	QCOMPARE(script("head -c 20000000 /dev/zero | sh -c 'sleep 4; wc -c'"), "20000000");
	QCOMPARE(script("for i in $(seq 100000); do echo; done | sh -c 'wc -l'"), "100000");

	// Nobody reads the rest.
	QCOMPARE(script("sh -c 'yes | head -c 5000000' | head -c 3"), "y\ny");
	QCOMPARE(script("yes | sh -c 'exit 3'; echo $?"), "3");
}

// A recorder that a script turned into is paused, resumed and stopped like the plugin's own.
void TestSandbox::hostProgramSignals() {
	auto* relay = this->window->findChild<QObject*>("relay");
	QVERIFY(relay);
	auto events = Recorder();
	relay->setProperty("hostPrograms", QStringList({"sh"}));
	QCOMPARE(startWorker(relay, events), "");

	const auto path = this->hostDir.filePath("recording");
	const auto recorded = [&] {
		QFile file(path);
		return file.open(QFile::ReadOnly) ? file.readAll() : QByteArray();
	};
	const auto grows = [&] {
		const auto before = recorded().size();
		QTest::qWait(400);
		return recorded().size() > before;
	};
	const auto signal = [&](int number) {
		sendTo(relay, "signal", {{"tag", "run"}, {"signal", number}});
	};

	const auto recorder = QString(
	                          "exec sh -c 'trap \"echo marked >> %1\" USR2 RTMIN; "
	                          "trap \"echo end >> %1; exit 3\" INT; "
	                          "while :; do echo frame >> %1; sleep 0.05; done'"
	)
	                          .arg(path);
	sendTo(relay, "run", {{"tag", "run"}, {"command", QJsonArray({"bash", "-c", recorder})}});
	QVERIFY(QTest::qWaitFor(grows));

	// NOLINTBEGIN(misc-include-cleaner)
	signal(SIGSTOP);
	QTest::qWait(300);
	QVERIFY(!grows());
	signal(SIGCONT);
	QVERIFY(QTest::qWaitFor(grows));

	signal(SIGUSR2);
	QTRY_COMPARE(recorded().count("marked"), 1);
	signal(SIGRTMIN);
	QTRY_COMPARE(recorded().count("marked"), 2);

	signal(SIGINT);
	QTRY_COMPARE(events.count("exited"), 1);
	// NOLINTEND(misc-include-cleaner)
	QCOMPARE(events.last("exited").value("exitCode").toInt(), 3);
	QVERIFY(recorded().endsWith("end\n"));

	// The same from a script, with what it left running in the background.
	const auto* script = "sh -c 'trap \"echo saved; exit 4\" INT; while :; do sleep 0.05; done' & "
	                     "sleep 1; kill -INT $!; wait $!; echo $?";
	const auto result = runProcess(relay, events, {"bash", "-c", script});
	QCOMPARE(result.value("stdout").toString(), "saved\n4\n");
}

// What records a video has to write the end of the file, whichever way it is stopped.
void TestSandbox::hostProgramFinishes() {
	auto* relay = this->window->findChild<QObject*>("relay");
	QVERIFY(relay);
	auto events = Recorder();
	relay->setProperty("hostPrograms", QStringList({"sh"}));
	QCOMPARE(startWorker(relay, events), "");

	const auto dir = this->hostDir.path() + '/';
	const auto start = [&](const QString& tag, const QString& onStop) {
		const auto ready = dir + tag + "-ready";
		const auto script = QString(
		                        "exec sh -c 'trap \"%1\" TERM; echo $$ > %2; "
		                        "while :; do echo frame; sleep 0.05; done'"
		)
		                        .arg(onStop, ready);
		sendTo(relay, "run", {{"tag", tag}, {"command", QJsonArray({"bash", "-c", script})}});

		const auto pid = [&] {
			QFile file(ready);
			return file.open(QFile::ReadOnly) ? file.readAll().trimmed().toLongLong() : 0;
		};

		return QTest::qWaitFor([&] { return pid() > 0; }) ? pid() : 0;
	};
	const auto saved = [&](const QString& name) { return dir + name + "-saved"; };
	const auto finish = [&](const QString& name) {
		return QString("sleep 0.5; echo saving; touch %1; exit").arg(saved(name));
	};

	QVERIFY(start("dropped", finish("dropped")) > 0);
	// Kills the program in the sandbox, which can no longer pass anything on.
	// NOLINTNEXTLINE(misc-include-cleaner)
	sendTo(relay, "signal", {{"tag", "dropped"}, {"signal", SIGKILL}});
	QTRY_VERIFY(QFile::exists(saved("dropped")));

	QVERIFY(start("left", finish("left")) > 0);
	const auto stubborn = start("stubborn", "");
	QVERIFY(stubborn > 0);
	relay->setProperty("running", false);
	QTRY_VERIFY(QFile::exists(saved("left")));
	QTRY_VERIFY_WITH_TIMEOUT(!isAlive(stubborn), 10000);
}

// A script that names the file of a host program reaches the shell's as well.
void TestSandbox::hostProgramPaths() {
	if (!QFile::exists("/usr/bin/cat")) QSKIP("No programs in /usr/bin here.");
	auto* relay = this->window->findChild<QObject*>("relay");
	QVERIFY(relay);
	auto events = Recorder();
	// On most systems the second is a link to another shell.
	relay->setProperty("hostPrograms", QStringList({"cat", "sh"}));
	QCOMPARE(startWorker(relay, events), "");

	const auto script = [&](const QString& text) {
		return runProcess(relay, events, {"bash", "-c", text}).value("stdout").toString();
	};

	const auto secret = this->hostDir.filePath("secret.txt");
	QCOMPARE(script("/usr/bin/cat " + secret), "host secret");
	QCOMPARE(script("/bin/cat " + secret), "host secret");
	QCOMPARE(script("/usr/bin/sh -c 'echo \"[$RELAY]\"'"), "[the shell's]\n");

	// Under its other names the same file is still the sandbox's own program.
	QCOMPARE(script("$(readlink -f /usr/bin/sh) -c 'echo \"[$RELAY]\"'"), "[]\n");
}

// Of a program that is named with a first argument, the rest is the sandbox's own.
void TestSandbox::hostProgramArguments() {
	auto* relay = this->window->findChild<QObject*>("relay");
	QVERIFY(relay);
	auto events = Recorder();
	relay->setProperty("hostPrograms", QStringList({"printenv RELAY"}));
	QCOMPARE(startWorker(relay, events), "");

	const auto output = [&](const QJsonArray& command) {
		return runProcess(relay, events, command).value("stdout").toString();
	};

	QCOMPARE(output({"printenv", "RELAY"}), "the shell's\n");
	QCOMPARE(output({"printenv", "XDG_RUNTIME_DIR"}), "/run/sandbox\n");
	QCOMPARE(output({"bash", "-c", "env -i PATH=\"$PATH\" printenv RELAY"}), "the shell's\n");
	QCOMPARE(output({"bash", "-c", "env -i PATH=\"$PATH\" OWN=1 printenv OWN"}), "1\n");

	const auto args = QJsonObject({{"command", QJsonArray({"printenv", "HOME"})}});
	const auto direct = ask(relay, events, "call", {{"name", "process"}, {"args", args}}, "called");
	QCOMPARE(direct.value("error").toString(), "not a program the shell runs for this worker");
}

// A program outside the sandbox works on the files the plugin means, not the host's.
void TestSandbox::workerFiles() {
	auto* relay = this->window->findChild<QObject*>("relay");
	QVERIFY(relay);
	auto events = Recorder();
	const auto readOnly = this->hostDir.filePath("read only");
	QVERIFY(QDir().mkpath(readOnly));
	QFile kept(readOnly + "/kept.txt");
	QVERIFY(kept.open(QFile::WriteOnly) && kept.write("kept") == 4);
	kept.close();

	auto* context = this->engine->rootContext();
	const auto reset = qScopeGuard([&] {
		relay->setProperty("running", false);
		relay->setProperty("readPaths", QStringList());
		relay->setProperty("hostPrograms", QStringList());
		context->setContextProperty("testFiles", QVariantList());
	});

	relay->setProperty("hostPrograms", QStringList({"cat", "sh", "dd"}));
	relay->setProperty("readPaths", QStringList({readOnly}));
	QCOMPARE(startWorker(relay, events), "");

	const auto inside = [&](const QString& text) {
		context->setContextProperty("testFiles", QVariantList());
		const auto result = runProcess(relay, events, {"bash", "-c", text});
		return result.value("stdout").toString() + result.value("stderr").toString();
	};

	// What the shell's program says, with the file that one of its arguments names.
	const auto outside = [&](const QJsonArray& command, const char* mode, int arg, int from = 0) {
		context->setContextProperty(
		    "testFiles",
		    QVariantList({QVariantMap({{"arg", arg}, {"from", from}, {"mode", mode}})})
		);
		// From a script, which hears why one is refused.
		auto line = QJsonArray({"bash", "-c", "\"$@\"", "bash"});
		for (const auto& part: command) line.append(part);
		const auto result = runProcess(relay, events, line);
		return result.value("stdout").toString() + result.value("stderr").toString();
	};

	// The host has another file at the same path.
	const auto shared = QStringLiteral("/tmp/%1.txt").arg(QDir(this->hostDir.path()).dirName());
	const auto removeShared = qScopeGuard([&] { QFile::remove(shared); });
	QFile hosts(shared);
	QVERIFY(hosts.open(QFile::WriteOnly) && hosts.write("host") == 4);
	hosts.close();

	QCOMPARE(inside("echo plugin > " + shared), "");
	QCOMPARE(outside({"cat", shared}, "read", 1), "plugin\n");
	// Also from a program that the first one starts, by a path that ends the same.
	const auto* text = "case $1 in *.txt) $(command -v head) \"$1\"; esac";
	QCOMPARE(outside({"sh", "-c", text, "sh", shared}, "read", 4), "plugin\n");

	outside({"dd", "if=/etc/hostname", "of=/tmp/made.png"}, "write", 2, 3);
	QCOMPARE(inside("[ -s /tmp/made.png ] && [ ! -x /tmp/made.png ] && echo made"), "made\n");
	QVERIFY(!QFile::exists("/tmp/made.png"));

	const auto* write = "echo written > \"$1\"";
	QCOMPARE(outside({"sh", "-c", write, "sh", shared}, "write", 4), "");
	QCOMPARE(outside({"sh", "-c", write, "sh", "/tmp/new.txt"}, "path", 4), "");
	QCOMPARE(inside("head -n 1 /tmp/new.txt " + shared + " | grep -c written"), "2\n");

	// Links that the plugin made lead to nothing it cannot reach itself.
	const auto secret = this->hostDir.filePath("secret.txt");
	const auto missing = this->hostDir.filePath("missing.txt");
	inside(
	    "ln -s " + secret + " /tmp/link; ln -s " + missing
	    + " /tmp/new; ln -s /proc/1/root/ /tmp/root"
	);
	QVERIFY(outside({"cat", "/tmp/link"}, "read", 1).contains("No such file"));
	QVERIFY(outside({"cat", "/tmp/root" + secret}, "read", 1).contains("symbolic links"));
	QVERIFY(outside({"cat", "/tmp/../../.." + secret}, "read", 1).contains("No such file"));
	QVERIFY(!outside({"sh", "-c", write, "sh", "/tmp/link"}, "write", 4).isEmpty());
	QVERIFY(!outside({"sh", "-c", write, "sh", "/tmp/new"}, "write", 4).isEmpty());
	QVERIFY(outside({"sh", "-c", write, "sh", "/tmp/link"}, "path", 4).contains("is a link"));
	QVERIFY(!QFile::exists(missing));
	QFile untouched(secret);
	QVERIFY(untouched.open(QFile::ReadOnly));
	QCOMPARE(untouched.readAll(), "host secret");
	QVERIFY(hosts.open(QFile::ReadOnly));
	QCOMPARE(hosts.readAll(), "host");

	// Neither a pipe, which would never end, nor what the kernel shows of a process.
	inside("mkfifo /run/sandbox/pipe");
	QVERIFY(outside({"cat", "/run/sandbox/pipe"}, "read", 1).contains("not a regular file"));
	QVERIFY(outside({"cat", "/proc/1/environ"}, "read", 1).contains("not a regular file"));

	const auto file = kept.fileName();
	QCOMPARE(outside({"cat", file}, "read", 1), "kept");
	QVERIFY(outside({"sh", "-c", write, "sh", file}, "write", 4).contains("Read-only"));
	QVERIFY(outside({"sh", "-c", write, "sh", readOnly + "/new"}, "write", 4).contains("Read-only"));
	QVERIFY(outside({"sh", "-c", write, "sh", "/etc/new"}, "write", 4).contains("Read-only"));
	QVERIFY(kept.open(QFile::ReadOnly));
	QCOMPARE(kept.readAll(), "kept");

	// A detached one keeps them for as long as it runs, and nothing is left of any.
	context->setContextProperty(
	    "testFiles",
	    QVariantList({QVariantMap({{"arg", 4}, {"mode", "write"}})})
	);
	relay->setProperty("askedFrom", QString());
	const auto* late = "sleep 0.3; echo late > \"$1\"";
	sendTo(relay, "detach", {{"command", QJsonArray({"sh", "-c", late, "sh", "/tmp/late.txt"})}});
	QTRY_VERIFY(!relay->property("askedFrom").toString().isEmpty());
	QTRY_COMPARE(inside("head /tmp/late.txt"), "late\n");
	const QDir runtime(QStandardPaths::writableLocation(QStandardPaths::RuntimeLocation));
	QTRY_COMPARE(runtime.entryList({"dux-files-*"}).size(), 0);
}

// A writable directory can be a link, as one that dotfiles are kept with.
void TestSandbox::linkedWritePath() {
	const auto real = this->hostDir.filePath("dotfiles/app");
	const auto config = this->hostDir.filePath("config");
	QVERIFY(QDir().mkpath(real) && QDir().mkpath(config));
	QVERIFY(QFile::link(real, config + "/app"));
	auto* relay = this->window->findChild<QObject*>("relay");
	QVERIFY(relay);
	const auto reset = qScopeGuard([&] {
		relay->setProperty("running", false);
		relay->setProperty("writePaths", QStringList());
		relay->setProperty("readPaths", QStringList());
		relay->setProperty("hostPrograms", QStringList());
	});

	relay->setProperty("hostPrograms", QStringList({"cat"}));
	relay->setProperty("writePaths", QStringList({config + "/app"}));

	// Also inside a directory that is shown read only.
	for (const auto& readPaths: {QStringList(), QStringList({config})}) {
		auto events = Recorder();
		relay->setProperty("running", false);
		relay->setProperty("readPaths", readPaths);
		QCOMPARE(startWorker(relay, events), "");
		const auto text =
		    QString("cd %1/app && echo $$ > file && mv file kept && head kept").arg(config);
		const auto result = runProcess(relay, events, {"bash", "-c", text});
		QCOMPARE(result.value("stderr").toString(), "");
		QFile kept(real + "/kept");
		QVERIFY(kept.open(QFile::ReadOnly));
		QCOMPARE(result.value("stdout").toString(), QString::fromUtf8(kept.readAll()));
	}

	// Where the link leads is another link, which a worker with the directory could have made.
	QVERIFY(QDir().rename(real, this->hostDir.filePath("elsewhere")));
	QVERIFY(QFile::link(this->hostDir.filePath("elsewhere"), real));
	relay->setProperty("running", false);
	relay->setProperty("readPaths", QStringList());
	relay->setProperty(
	    "writePaths",
	    QStringList({config + "/app", this->hostDir.filePath("dotfiles")})
	);
	auto events = Recorder();
	QVERIFY(startWorker(relay, events).contains("could have made"));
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
	// For files by their number, which needs no privileges.
	report("fanotify", syscall(SYS_fanotify_init, FAN_REPORT_FID, 0));
	aio_context_t context = 0;
	report("aio", syscall(SYS_io_setup, 1, &context));
	const auto large = QByteArray(1048576, 'x');
	report("locked memory", mlock(large.constData(), large.size()));
	report("tiocsti", ioctl(STDIN_FILENO, TIOCSTI, "x")); // NOLINT(misc-include-cleaner)
	report("unix", socket(AF_UNIX, SOCK_STREAM, 0));
	std::array<int, 2> pair {};

	// The shell would wait for it when it closes one that the worker sent.
	linger waits = {.l_onoff = 1, .l_linger = 3600};
	socklen_t size = sizeof(waits);
	socketpair(AF_UNIX, SOCK_STREAM, 0, pair.data());
	const auto set =
	    setsockopt(pair[0], SOL_SOCKET, SO_LINGER, &waits, size); // NOLINT(misc-include-cleaner)
	getsockopt(pair[0], SOL_SOCKET, SO_LINGER, &waits, &size);    // NOLINT(misc-include-cleaner)
	printf("linger: %s\n", set == 0 && waits.l_onoff == 0 ? "ignored" : "set");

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
