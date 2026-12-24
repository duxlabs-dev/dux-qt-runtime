#include "layers.hpp"
#include <array>
#include <initializer_list>

#include <qcolor.h>
#include <qguiapplication.h>
#include <qimage.h>
#include <qjsonarray.h>
#include <qjsonobject.h>
#include <qjsonvalue.h>
#include <qlist.h>
#include <qmargins.h>
#include <qnamespace.h>
#include <qobject.h>
#include <qobjectdefs.h>
#include <qpoint.h>
#include <qqmlapplicationengine.h>
#include <qqmlcontext.h>
#include <qquickwindow.h>
#include <qrgb.h>
#include <qscreen.h>
#include <qsgrendererinterface.h>
#include <qsize.h>
#include <qstring.h>
#include <qtenvironmentvariables.h>
#include <qtestcase.h>
#include <qtestmouse.h>
#include <qtestsupport_core.h>
#include <qurl.h>
#include <qvariant.h>

#include "../../core/qmlglobal.hpp"
#include "../../core/region.hpp"
#include "../../core/reload.hpp"
#include "../../core/types.hpp"
#include "../../window/panelinterface.hpp"
#include "../../window/popupwindow.hpp"
#include "../../window/proxywindow.hpp"
#include "../compositor.hpp"
#include "../sandbox.hpp"
#include "support.hpp"

QList<QObject*> TestLayers::windows() const {
	QList<QObject*> found;

	for (auto* child: this->sandbox->findChildren<QObject*>()) {
		if (child->inherits("qs::wayland::layershell::WlrLayershell")) found.append(child);
	}

	return found;
}

QList<QObject*> TestLayers::popups() const {
	QList<QObject*> found;

	for (auto* child: this->sandbox->findChildren<QObject*>()) {
		if (child->inherits("ProxyPopupWindow")) found.append(child);
	}

	return found;
}

QList<QObject*> TestLayers::floating() const {
	QList<QObject*> found;

	for (auto* child: this->sandbox->findChildren<QObject*>()) {
		if (child->inherits("ProxyFloatingWindow")) found.append(child);
	}

	return found;
}

QQuickWindow* TestLayers::backing(QObject* window) {
	return window->property("_backingWindow").value<QQuickWindow*>();
}

void TestLayers::send(const QString& name, const QJsonObject& data) {
	sendTo(this->sandbox, name, data);
}

void TestLayers::initTestCase() {
	this->engine = new QQmlApplicationEngine(this);
	auto* context = this->engine->rootContext();
	context->setContextProperty("testWorkerDir", QStringLiteral(SANDBOX_TEST_DATA "/worker"));
	this->engine->load(QUrl::fromLocalFile(QStringLiteral(SANDBOX_TEST_DATA "/host.qml")));
	QCOMPARE(this->engine->rootObjects().size(), 1);

	this->sandbox = this->engine->rootObjects().first()->findChild<QObject*>("allowed");
	QVERIFY(this->sandbox);

	if (!this->sandbox->property("available").toBool()) {
		QSKIP(
		    qPrintable("No sandbox here: " + this->sandbox->property("unavailableReason").toString())
		);
	}

	QCOMPARE(startWorker(this->sandbox, this->events), "");
}

void TestLayers::cleanupTestCase() { delete this->engine; }

void TestLayers::screens() {
	QTRY_COMPARE(this->events.count("screens"), 1);
	const auto seen = this->events.last("screens");

	QJsonArray names;
	for (auto* screen: QGuiApplication::screens()) names.append(screen->name());
	QCOMPARE(seen.value("names").toArray(), names);

	const auto size = QGuiApplication::screens().first()->geometry().size();
	QCOMPARE(seen.value("width").toInt(), size.width());
	QCOMPARE(seen.value("height").toInt(), size.height());
}

void TestLayers::panel() {
	QCOMPARE(this->windows().size(), 0);

	this->send("show", {{"window", "bar"}, {"visible", true}});
	QTRY_COMPARE_WITH_TIMEOUT(this->windows().size(), 1, 10000);

	auto* window = this->windows().first();
	const auto screen = QGuiApplication::primaryScreen()->geometry().size();
	QTRY_COMPARE_WITH_TIMEOUT(window->property("width").toInt(), screen.width(), 10000);
	QCOMPARE(window->property("height").toInt(), 40);

	const auto anchors = window->property("anchors").value<Anchors>();
	QVERIFY(anchors.mTop && anchors.mLeft && anchors.mRight && !anchors.mBottom);
	QCOMPARE(window->property("exclusiveZone").toInt(), 40);
	QCOMPARE(window->property("namespace").toString(), "test:bar");
	QCOMPARE(window->property("layer").toInt(), 2);
	QCOMPARE(window->property("keyboardFocus").toInt(), 0);

	QTRY_COMPARE_WITH_TIMEOUT(
	    this->events.last("size", "bar").value("width").toInt(),
	    screen.width(),
	    10000
	);
	QCOMPARE(this->events.last("size", "bar").value("height").toInt(), 40);

	auto* content = window->findChild<QObject*>("content");
	QVERIFY(content);
	QTRY_VERIFY_WITH_TIMEOUT(content->property("mapped").toBool(), 10000);
	QCOMPARE(content->property("surfaceSize").toSize(), QSize(screen.width(), 40));

	QTRY_COMPARE_WITH_TIMEOUT(
	    TestLayers::backing(window)->grabWindow().pixelColor(30, 20),
	    QColor("#00ff00"),
	    10000
	);

	QTest::mouseClick(TestLayers::backing(window), Qt::LeftButton, {}, QPoint(33, 12));
	QTRY_COMPARE(this->events.count("clicked"), 1);
	QCOMPARE(this->events.last("clicked").value("x").toInt(), 33);
	QCOMPARE(this->events.last("clicked").value("y").toInt(), 12);

	this->send("height", {{"window", "bar"}, {"height", 64}});
	QTRY_COMPARE_WITH_TIMEOUT(window->property("height").toInt(), 64, 10000);
	QTRY_COMPARE_WITH_TIMEOUT(this->events.last("size", "bar").value("height").toInt(), 64, 10000);

	QTRY_COMPARE_WITH_TIMEOUT(content->property("surfaceSize").toSize().height(), 64, 10000);
	// Not a new window.
	QCOMPARE(this->windows(), QList<QObject*>({window}));
}

void TestLayers::panelPopups() {
	this->send("menu", {{"visible", true}});
	QTRY_COMPARE_WITH_TIMEOUT(this->popups().size(), 1, 10000);

	auto* popup = this->popups().first();
	QTRY_VERIFY_WITH_TIMEOUT(popup->property("visible").toBool(), 10000);
	QTRY_COMPARE_WITH_TIMEOUT(popup->property("width").toInt(), 80, 10000);
	QCOMPARE(popup->property("height").toInt(), 50);

	this->send("menu", {{"visible", false}});
	QTRY_COMPARE_WITH_TIMEOUT(this->popups().size(), 0, 10000);

	// Far off the panel.
	this->send("far", {{"visible", true}});
	QTRY_COMPARE_WITH_TIMEOUT(this->popups().size(), 1, 10000);

	auto* anchor = this->popups().first()->property("anchor").value<QObject*>();
	QVERIFY(anchor);
	const auto rect = anchor->property("rect").value<Box>();
	auto* panel = this->windows().first();
	QVERIFY(rect.x <= panel->property("width").toInt() + qs::sandbox::limits::MAX_POPUP_OFFSET);
	QVERIFY(rect.y <= panel->property("height").toInt() + qs::sandbox::limits::MAX_POPUP_OFFSET);

	this->send("far", {{"visible", false}});
	QTRY_COMPARE_WITH_TIMEOUT(this->popups().size(), 0, 10000);
}

void TestLayers::overlayMask() {
	this->send("show", {{"window", "card"}, {"visible", true}});
	QTRY_COMPARE_WITH_TIMEOUT(this->windows().size(), 2, 10000);

	auto* window = this->windows().last();
	QTRY_COMPARE_WITH_TIMEOUT(window->property("width").toInt(), 120, 10000);
	QCOMPARE(window->property("height").toInt(), 60);

	const auto anchors = window->property("anchors").value<Anchors>();
	QVERIFY(anchors.mBottom && anchors.mRight && !anchors.mTop && !anchors.mLeft);
	const auto margins = window->property("margins").value<Margins>();
	QCOMPARE(margins.bottom, 10);
	QCOMPARE(margins.right, 20);
	QCOMPARE(window->property("layer").toInt(), 3);
	QCOMPARE(window->property("keyboardFocus").toInt(), 1);
	QCOMPARE(window->property("exclusionMode").toInt(), static_cast<int>(ExclusionMode::Ignore));
	// An invalid namespace is replaced.
	QCOMPARE(window->property("namespace").toString(), "plugin");

	QTRY_COMPARE_WITH_TIMEOUT(
	    TestLayers::backing(window)->grabWindow().pixelColor(100, 30),
	    QColor("#ff00ff"),
	    10000
	);

	QTRY_VERIFY_WITH_TIMEOUT(window->property("mask").value<PendingRegion*>() != nullptr, 10000);
	auto* mask = window->property("mask").value<PendingRegion*>();
	QCOMPARE(mask->applyTo(QRect(0, 0, 120, 60)), QRegion(0, 0, 60, 60));

	// Only what changes it has the shell work it out again.
	auto changes = 0;
	const QObject counting;
	auto* proxy = qobject_cast<ProxyWindowBase*>(window);
	QObject::connect(proxy, &ProxyWindowBase::maskChanged, &counting, [&] { changes++; });
	QObject::connect(mask, &PendingRegion::changed, &counting, [&] { changes++; });
	this->send("keyboard", {{"keyboard", 0}});
	QTRY_COMPARE_WITH_TIMEOUT(window->property("keyboardFocus").toInt(), 0, 10000);
	this->send("keyboard", {{"keyboard", 1}});
	QTRY_COMPARE_WITH_TIMEOUT(window->property("keyboardFocus").toInt(), 1, 10000);
	QCOMPARE(changes, 0);
}

// Any window of a worker can show what is typed into another one of it, so all the marks warn
// while one can have the keyboard.
void TestLayers::windowMarks() {
	auto* bar = this->windows().first();
	auto* card = this->windows().last();
	auto* onBar = bar->findChild<QObject*>("mark");
	auto* onCard = card->findChild<QObject*>("mark");
	QVERIFY(onBar && onCard);

	QCOMPARE(onBar->property("keyboard").toBool(), true);
	QCOMPARE(onBar->property("window").value<QObject*>(), bar);
	QCOMPARE(onCard->property("keyboard").toBool(), true);
	QCOMPARE(onCard->property("window").value<QObject*>(), card);

	QTRY_COMPARE_WITH_TIMEOUT(
	    TestLayers::backing(bar)->grabWindow().pixelColor(30, 10),
	    QColor("#ff0000"),
	    10000
	);
	QTRY_COMPARE_WITH_TIMEOUT(
	    TestLayers::backing(card)->grabWindow().pixelColor(30, 10),
	    QColor("#ff0000"),
	    10000
	);

	this->send("menu", {{"visible", true}});
	QTRY_COMPARE_WITH_TIMEOUT(this->popups().size(), 1, 10000);
	auto* menu = this->popups().first();
	auto* onMenu = menu->findChild<QObject*>("mark");
	QVERIFY(onMenu);
	QCOMPARE(onMenu->property("window").value<QObject*>(), menu);
	QCOMPARE(onMenu->property("keyboard").toBool(), true);
	QTRY_VERIFY_WITH_TIMEOUT(menu->property("visible").toBool(), 10000);
	QTRY_COMPARE_WITH_TIMEOUT(
	    TestLayers::backing(menu)->grabWindow().pixelColor(30, 10),
	    QColor("#ff0000"),
	    10000
	);

	// None, on demand, exclusive.
	for (const auto focus: {0, 2, 1}) {
		this->send("keyboard", {{"keyboard", focus}});
		QTRY_COMPARE_WITH_TIMEOUT(card->property("keyboardFocus").toInt(), focus, 10000);

		for (const auto* mark: {onBar, onCard, onMenu}) {
			QCOMPARE(mark->property("keyboard").toBool(), focus != 0);
		}
	}

	this->send("menu", {{"visible", false}});
	QTRY_COMPARE_WITH_TIMEOUT(this->popups().size(), 0, 10000);

	this->send("show", {{"window", "card"}, {"visible", false}});
	QTRY_COMPARE_WITH_TIMEOUT(this->windows().size(), 1, 10000);
	QCOMPARE(onBar->property("keyboard").toBool(), false);
	QTRY_COMPARE_WITH_TIMEOUT(
	    TestLayers::backing(bar)->grabWindow().pixelColor(30, 10),
	    QColor("#ffffff"),
	    10000
	);
	this->send("show", {{"window", "card"}, {"visible", true}});
	QTRY_COMPARE_WITH_TIMEOUT(this->windows().size(), 2, 10000);
	QCOMPARE(onBar->property("keyboard").toBool(), true);
}

// The mark is at the top of a window, or at the bottom if the top may be covered.
void TestLayers::geometryLimits() {
	const auto screen = QGuiApplication::primaryScreen()->geometry().size();
	const auto width = screen.width();
	const auto height = screen.height();
	auto* card = this->windows().last();
	auto* mark = card->findChild<QObject*>("mark");
	QVERIFY(mark);

	struct Case {
		const char* name;
		QJsonObject asked;
		QSize size;
		// Left, top, right and bottom.
		QMargins margins;
		bool atBottom;
	};

	const auto sides = [](std::initializer_list<const char*> names) {
		QJsonArray list;
		for (const auto* name: names) list.append(name);
		return list;
	};

	const auto far = QJsonObject({{"top", 5000}, {"bottom", 5000}, {"left", 5000}, {"right", 5000}});
	const auto below = QJsonObject({{"top", -90}, {"bottom", -90}, {"left", -90}, {"right", -90}});

	// The bar reserves 40 at the top.
	const std::array cases = {
	    Case {
	        .name = "negative margins",
	        .asked =
	            {{"width", 300},
	             {"height", 200},
	             {"anchors", sides({"top", "left"})},
	             {"margins", below}},
	        .size = QSize(300, 200),
	        .margins = QMargins(0, 0, 0, 0),
	        .atBottom = false,
	    },
	    Case {
	        .name = "margins past the opposite corner",
	        .asked =
	            {{"width", 300},
	             {"height", 200},
	             {"anchors", sides({"bottom", "right"})},
	             {"margins", far}},
	        .size = QSize(300, 200),
	        .margins = QMargins(0, 0, width - 300, height - 200),
	        .atBottom = false,
	    },
	    Case {
	        .name = "larger than the screen",
	        .asked = {{"width", 5000}, {"height", 5000}, {"anchors", sides({"bottom"})}, {"zone", 0}},
	        .size = screen,
	        .margins = QMargins(0, 0, 0, 0),
	        .atBottom = true,
	    },
	    Case {
	        .name = "pushed up against the bar",
	        .asked =
	            {{"width", 300},
	             {"height", 100},
	             {"anchors", sides({"bottom"})},
	             {"margins", far},
	             {"zone", 0}},
	        .size = QSize(300, 100),
	        .margins = QMargins(0, 0, 0, height - 40 - 100),
	        .atBottom = true,
	    },
	    Case {
	        .name = "at the bottom",
	        .asked = {{"width", 300}, {"height", 100}, {"anchors", sides({"bottom"})}, {"zone", 0}},
	        .size = QSize(300, 100),
	        .margins = QMargins(0, 0, 0, 0),
	        .atBottom = false,
	    },
	    Case {
	        .name = "too tall, at the top",
	        .asked = {{"width", 300}, {"height", 5000}, {"anchors", sides({"top"})}, {"zone", 0}},
	        .size = QSize(300, height),
	        .margins = QMargins(0, 0, 0, 0),
	        .atBottom = false,
	    },
	    Case {
	        .name = "stretched with no room",
	        .asked =
	            {{"width", 300},
	             {"height", 1},
	             {"anchors", sides({"top", "bottom", "left"})},
	             {"margins", far}},
	        .size = QSize(300, 1),
	        .margins = QMargins(width - 300, height - 1, 0, 0),
	        .atBottom = false,
	    },
	};

	for (const auto& [name, asked, size, margins, atBottom]: cases) {
		this->send("geometry", asked);
		const auto now = [&] {
			const auto set = card->property("margins").value<Margins>();
			return QMargins(set.left, set.top, set.right, set.bottom) == margins
			    && card->property("implicitWidth").toInt() == size.width()
			    && card->property("implicitHeight").toInt() == size.height()
			    && mark->property("atBottom").toBool() == atBottom;
		};
		QVERIFY2(QTest::qWaitFor(now, 5000), name);
	}

	// All the worker's exclusive zones together get a quarter of the screen.
	this->send(
	    "geometry",
	    {{"width", 300}, {"height", 100}, {"anchors", sides({"bottom"})}, {"zone", 5000}}
	);
	QTRY_COMPARE_WITH_TIMEOUT(card->property("exclusiveZone").toInt(), height / 4 - 40, 5000);

	// What later tests expect.
	this->send(
	    "geometry",
	    {{"width", 120},
	     {"height", 60},
	     {"anchors", sides({"bottom", "right"})},
	     {"margins", QJsonObject({{"bottom", 10}, {"right", 20}})}}
	);
	QTRY_COMPARE_WITH_TIMEOUT(card->property("width").toInt(), 120, 5000);
}

void TestLayers::hiddenWindows() {
	const auto windows = this->windows();
	QCOMPARE(windows.size(), 2);
	auto* bar = windows.first();
	auto* card = windows.last();
	const auto pixel = [](QObject* window) {
		return TestLayers::backing(window)->grabWindow().pixelColor(30, 10);
	};
	const auto input = [](QObject* window) {
		return window->property("mask").value<PendingRegion*>()->applyTo(QRect(0, 0, 120, 60));
	};

	this->send("menu", {{"visible", true}});
	QTRY_COMPARE_WITH_TIMEOUT(this->popups().size(), 1, 10000);
	QTRY_VERIFY_WITH_TIMEOUT(this->popups().first()->property("visible").toBool(), 10000);
	QTRY_COMPARE_WITH_TIMEOUT(pixel(card), QColor("#ff0000"), 10000);
	const auto takes = input(card);
	QVERIFY(!takes.isEmpty());
	QCOMPARE(card->property("keyboardFocus").toInt(), 1);

	this->sandbox->setProperty("windowsHidden", true);
	// The format of the grab may have no alpha.
	const auto clear = QColor(Qt::black).rgb() & RGB_MASK;
	QTRY_COMPARE_WITH_TIMEOUT(pixel(bar).rgb() & RGB_MASK, clear, 5000);
	QTRY_COMPARE_WITH_TIMEOUT(pixel(card).rgb() & RGB_MASK, clear, 5000);
	QCOMPARE(input(bar), QRegion());
	QCOMPARE(input(card), QRegion());
	QCOMPARE(card->property("keyboardFocus").toInt(), 0);
	QTRY_COMPARE_WITH_TIMEOUT(this->popups().size(), 0, 10000);

	// Nothing the worker asks for shows meanwhile.
	this->send("menu", {{"visible", false}});
	this->send("menu", {{"visible", true}});
	this->send("keyboard", {{"keyboard", 2}});
	ask(this->sandbox, this->events, "ping", {}, "pong");
	QTest::qWait(100);
	QCOMPARE(this->popups().size(), 0);
	QCOMPARE(card->property("keyboardFocus").toInt(), 0);
	QCOMPARE(input(card), QRegion());
	QCOMPARE(this->windows(), windows);

	// Nor does it draw what nobody sees.
	auto frames = 0;
	const QObject counting;
	QObject::connect(TestLayers::backing(bar), &QQuickWindow::frameSwapped, &counting, [&frames] {
		frames++;
	});
	this->send("animate", {{"running", true}});
	ask(this->sandbox, this->events, "ping", {}, "pong");
	QTest::qWait(300);
	QCOMPARE_LT(frames, 5);

	this->send("menu", {{"visible", false}});
	this->send("keyboard", {{"keyboard", 1}});
	this->sandbox->setProperty("windowsHidden", false);
	QTRY_VERIFY_WITH_TIMEOUT(frames > 10, 5000);
	this->send("animate", {{"running", false}});
	QTRY_COMPARE_WITH_TIMEOUT(pixel(card), QColor("#ff0000"), 10000);
	QTRY_COMPARE_WITH_TIMEOUT(card->property("keyboardFocus").toInt(), 1, 10000);
	QCOMPARE(input(card), takes);
}

void TestLayers::popupGrab() {
	this->send("menuOnClick", {});
	ask(this->sandbox, this->events, "ping", {}, "pong");

	// The compositor closes the popup at once, as it has not seen this press.
	auto grabbed = 0;
	auto* session = qobject_cast<qs::sandbox::Sandbox*>(this->sandbox)->session();
	const auto watching = QObject::connect(
	    session,
	    &qs::sandbox::ClientSession::popupWindowMade,
	    this,
	    [&, this](QObject* window) {
		    auto* popup = qobject_cast<ProxyPopupWindow*>(window);
		    QObject::connect(popup, &ProxyWindowBase::windowConnected, this, [&grabbed, popup] {
			    const auto type = popup->backingWindow()->flags() & Qt::WindowType_Mask;
			    if (type == Qt::Popup) grabbed++;
		    });
	    }
	);

	auto* bar = TestLayers::backing(this->windows().first());
	QTest::mousePress(bar, Qt::LeftButton, {}, QPoint(33, 12));
	QTRY_COMPARE_WITH_TIMEOUT(grabbed, 1, 5000);
	QTest::mouseRelease(bar, Qt::LeftButton, {}, QPoint(33, 12));
	QObject::disconnect(watching);

	this->send("menu", {{"visible", false}});
	QTRY_COMPARE_WITH_TIMEOUT(this->popups().size(), 0, 10000);
}

void TestLayers::floatingWindow() {
	// The worker's SandboxWindow gets none.
	QCOMPARE(this->floating().size(), 0);

	this->send("show", {{"window", "floater"}, {"visible", true}});
	QTRY_COMPARE_WITH_TIMEOUT(this->floating().size(), 1, 10000);

	auto* proxy = this->floating().first();
	auto* window = proxy->parent();
	QCOMPARE(window->property("title").toString(), "Floater");
	QCOMPARE(window->property("minimumSize").toSize(), QSize(100, 80));

	auto* mark = window->findChild<QObject*>("mark");
	QVERIFY(mark);
	QCOMPARE(mark->property("window").value<QObject*>(), window);
	QCOMPARE(mark->property("keyboard").toBool(), true);

	// The user can focus it, so the marks warn whatever the other windows ask for.
	auto* onBar = this->windows().first()->findChild<QObject*>("mark");
	QVERIFY(onBar);
	this->send("keyboard", {{"keyboard", 0}});
	QTRY_COMPARE_WITH_TIMEOUT(this->windows().last()->property("keyboardFocus").toInt(), 0, 10000);
	QCOMPARE(mark->property("keyboard").toBool(), true);
	QCOMPARE(onBar->property("keyboard").toBool(), true);

	// The compositor may have chosen another size.
	auto* backing = TestLayers::backing(proxy);
	QVERIFY(backing);
	QTRY_VERIFY_WITH_TIMEOUT(backing->isExposed(), 10000);
	QTRY_COMPARE_WITH_TIMEOUT(
	    this->events.last("size", "floater").value("width").toInt(),
	    backing->width(),
	    10000
	);
	QTRY_COMPARE_WITH_TIMEOUT(
	    this->events.last("size", "floater").value("height").toInt(),
	    backing->height(),
	    10000
	);
	QTRY_COMPARE_WITH_TIMEOUT(backing->grabWindow().pixelColor(20, 20), QColor("#0000ff"), 10000);

	this->send("least", {{"width", 160}, {"height", 0}});
	QTRY_COMPARE_WITH_TIMEOUT(window->property("minimumSize").toSize(), QSize(160, 0), 5000);

	// Closed by the user.
	this->events.clear();
	window->setProperty("visible", false);
	QTRY_COMPARE_WITH_TIMEOUT(this->events.count("floater"), 1, 10000);
	QCOMPARE(this->events.last("floater").value("visible").toBool(), false);
	QTRY_COMPARE_WITH_TIMEOUT(this->floating().size(), 0, 10000);
	QCOMPARE(onBar->property("keyboard").toBool(), false);
	this->send("keyboard", {{"keyboard", 1}});
	QTRY_COMPARE_WITH_TIMEOUT(onBar->property("keyboard").toBool(), true, 10000);

	// Shown again, and larger than the screen.
	const auto screen = QGuiApplication::primaryScreen()->size();
	this->send("show", {{"window", "floater"}, {"visible", false}});
	this->send("least", {{"width", screen.width() + 200}, {"height", screen.height() + 100}});
	this->send("show", {{"window", "floater"}, {"visible", true}});
	QTRY_COMPARE_WITH_TIMEOUT(this->floating().size(), 1, 10000);
	window = this->floating().first()->parent();
	QCOMPARE(window->property("minimumSize").toSize(), screen);
	QCOMPARE(window->property("implicitHeight").toInt(), screen.height());

	this->send("show", {{"window", "floater"}, {"visible", false}});
	QTRY_COMPARE_WITH_TIMEOUT(this->floating().size(), 0, 10000);
	this->send("least", {{"width", 100}, {"height", 80}});
}

// Eight, of both kinds together.
void TestLayers::windowLimit() {
	QCOMPARE(this->windows().size(), 2);
	this->send("show", {{"window", "floater"}, {"visible", true}});
	QTRY_COMPARE_WITH_TIMEOUT(this->floating().size(), 1, 10000);

	this->send("more", {{"count", 6}});
	QTRY_COMPARE_WITH_TIMEOUT(this->windows().size(), 7, 10000);
	ask(this->sandbox, this->events, "ping", {}, "pong");
	QTest::qWait(100);
	QCOMPARE(this->windows().size(), 7);
	QCOMPARE(this->floating().size(), 1);

	this->send("more", {{"count", 0}});
	this->send("show", {{"window", "floater"}, {"visible", false}});
	QTRY_COMPARE_WITH_TIMEOUT(this->windows().size(), 2, 10000);
	QTRY_COMPARE_WITH_TIMEOUT(this->floating().size(), 0, 10000);
}

void TestLayers::stop() {
	QCOMPARE(this->windows().size(), 2);
	this->sandbox->setProperty("running", false);
	QTRY_COMPARE_WITH_TIMEOUT(this->windows().size(), 0, 10000);
	QCOMPARE(this->sandbox->findChildren<QObject*>("mark").size(), 0);
}

// The shell's own mark on a popup can be a button that ends the worker, and so the popup.
void TestLayers::stopFromPopup() {
	auto* embedding = this->engine->rootObjects().first()->findChild<QObject*>("embedding");
	QVERIFY(embedding);
	// What the engine of a shell does.
	qobject_cast<Reloadable*>(embedding)->reload(nullptr);
	this->events.clear();
	QCOMPARE(startWorker(this->sandbox, this->events), "");
	this->send("inner", {{"visible", true}});

	const auto popup = [&] {
		for (auto* child: embedding->findChildren<QObject*>()) {
			if (child->inherits("ProxyPopupWindow")) return child;
		}

		return static_cast<QObject*>(nullptr);
	};

	QTRY_VERIFY_WITH_TIMEOUT(popup() != nullptr, 10000);
	QTRY_VERIFY_WITH_TIMEOUT(popup()->property("visible").toBool(), 10000);
	auto* mark = popup()->findChild<QObject*>("mark");
	QVERIFY(mark);

	mark->setProperty("stops", true);
	QTest::mouseClick(TestLayers::backing(popup()), Qt::LeftButton, {}, QPoint(33, 12));
	QVERIFY(!this->sandbox->property("running").toBool());
	QTRY_VERIFY(popup() == nullptr);
	embedding->setProperty("visible", false);
}

void TestLayers::withoutPermission() {
	auto* refused = this->engine->rootObjects().first()->findChild<QObject*>("refused");
	QVERIFY(refused);
	this->sandbox = refused;

	auto said = Recorder();
	QCOMPARE(startWorker(refused, said), "");
	QTRY_COMPARE(said.count("screens"), 1);
	QCOMPARE(said.last("screens").value("names").toArray(), QJsonArray({"sandbox"}));

	sendTo(refused, "show", {{"window", "bar"}, {"visible", true}});
	ask(refused, said, "ping", {}, "pong");
	// The answer does not come over the Wayland connection, which may be behind.
	QTest::qWait(300);
	QCOMPARE(this->windows().size(), 0);
	QVERIFY(refused->property("running").toBool());
	refused->setProperty("running", false);
}

// The library's replacement of wl_proxy_get_listener needs this. The launcher does it for a shell.
void installWlProxySafeDeref(); // NOLINT(misc-use-internal-linkage)

int main(int argc, char** argv) {
	if (!useTestCompositor()) return 0;
	const PrivateHome home;
	QQuickWindow::setGraphicsApi(QSGRendererInterface::Software);
	installWlProxySafeDeref();

	const QGuiApplication app(argc, argv);
	QuickshellTracked::init();
	TestLayers test;
	return QTest::qExec(&test, argc, argv);
}
