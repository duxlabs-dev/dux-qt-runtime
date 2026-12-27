#include "lazyloader.hpp"
#include <memory>

#include <qbytearray.h>
#include <qcoreevent.h>
#include <qfile.h>
#include <qlogging.h>
#include <qobject.h>
#include <qpointer.h>
#include <qqml.h>
#include <qqmlcomponent.h>
#include <qqmlengine.h>
#include <qqmlincubator.h>
#include <qsignalspy.h>
#include <qstring.h>
#include <qtemporarydir.h>
#include <qtest.h>
#include <qtestcase.h>
#include <qtestsupport_core.h>
#include <qurl.h>

#include "../lazyloader.hpp"

namespace {

// Keeps asynchronous incubation pending until run() is called.
class ManualController: public QQmlIncubationController {
public:
	void run() {
		while (this->incubatingObjectCount() > 0) this->incubateFor(100);
	}
};

struct Fixture {
	Fixture() {
		this->write("a.qml", "import QtQml\nQtObject { objectName: \"a\" }");
		this->write("b.qml", "import QtQml\nQtObject { objectName: \"b\" }");
		this->write("required.qml", "import QtQml\nQtObject { required property int value }");

		this->engine.setIncubationController(&this->controller);
		QQmlEngine::setContextForObject(&this->loader, this->engine.rootContext());
		this->loader.reload(nullptr);
	}

	void write(const QString& name, const QByteArray& data) const {
		auto file = QFile(this->dir.filePath(name));
		if (!file.open(QFile::WriteOnly) || file.write(data) != data.size()) qFatal("write failed");
	}

	[[nodiscard]] QUrl url(const QString& name) const {
		return QUrl::fromLocalFile(this->dir.filePath(name));
	}

	// Stays in the Loading status until events are processed.
	std::unique_ptr<QQmlComponent> loading(const QString& name) {
		return std::make_unique<QQmlComponent>(
		    &this->engine,
		    this->url(name),
		    QQmlComponent::Asynchronous
		);
	}

	std::unique_ptr<QQmlComponent> ready(const QString& name) {
		return std::make_unique<QQmlComponent>(&this->engine, this->url(name));
	}

	// Lets components finish loading and pending creations complete.
	void settle() {
		QTest::qWait(50);
		this->controller.run();
		QTest::qWait(10);
	}

	QTemporaryDir dir;
	ManualController controller;
	QQmlEngine engine;
	LazyLoader loader;
};

void addCancelRows() {
	QTest::addColumn<QByteArray>("property");
	QTest::newRow("loading") << QByteArray("loading");
	QTest::newRow("activeAsync") << QByteArray("activeAsync");
}

} // namespace

void TestLazyLoader::waitsForComponent() {
	Fixture f;
	auto component = f.loading("a.qml");
	QVERIFY(component->isLoading());
	f.loader.setComponent(component.get());

	const auto loading = QSignalSpy(&f.loader, &LazyLoader::loadingChanged);
	const auto active = QSignalSpy(&f.loader, &LazyLoader::activeChanged);
	f.loader.setActive(true);
	QVERIFY(f.loader.isLoading());
	QVERIFY(!f.loader.isActive());

	QTRY_VERIFY(f.loader.isActive());
	QVERIFY(!f.loader.isLoading());
	QCOMPARE(f.loader.item()->objectName(), "a");
	QCOMPARE(loading.count(), 2);
	QCOMPARE(active.count(), 1);
}

void TestLazyLoader::cancelWhileWaiting_data() { addCancelRows(); }

void TestLazyLoader::cancelWhileWaiting() {
	QFETCH(const QByteArray, property);
	Fixture f;
	auto component = f.loading("a.qml");
	f.loader.setComponent(component.get());

	const auto loading = QSignalSpy(&f.loader, &LazyLoader::loadingChanged);
	f.loader.setProperty(property, true);
	QVERIFY(f.loader.isLoading());
	f.loader.setProperty(property, false);
	QVERIFY(!f.loader.isLoading());
	QCOMPARE(loading.count(), 2);

	f.settle();
	QVERIFY(!f.loader.isActive());
}

void TestLazyLoader::cancelWhileIncubating_data() { addCancelRows(); }

void TestLazyLoader::cancelWhileIncubating() {
	QFETCH(const QByteArray, property);
	Fixture f;
	auto component = f.ready("a.qml");
	f.loader.setComponent(component.get());

	const auto loading = QSignalSpy(&f.loader, &LazyLoader::loadingChanged);
	f.loader.setProperty(property, true);
	QVERIFY(f.loader.isLoading());
	f.loader.setProperty(property, false);
	QVERIFY(!f.loader.isLoading());
	QCOMPARE(loading.count(), 2);

	f.settle();
	QVERIFY(!f.loader.isActive());

	f.loader.setProperty(property, true);
	f.settle();
	QVERIFY(f.loader.isActive());
}

void TestLazyLoader::cancelFromLoadingChanged() {
	Fixture f;
	auto component = f.ready("a.qml");
	f.loader.setComponent(component.get());

	QObject::connect(&f.loader, &LazyLoader::loadingChanged, &f.loader, [&] {
		if (f.loader.isLoading()) f.loader.setLoading(false);
	});

	f.loader.setLoading(true);
	QVERIFY(!f.loader.isLoading());
	f.settle();
	QVERIFY(!f.loader.isActive());
}

void TestLazyLoader::activateFromLoadingChanged() {
	Fixture f;
	auto component = f.ready("a.qml");
	f.loader.setComponent(component.get());

	QObject::connect(&f.loader, &LazyLoader::loadingChanged, &f.loader, [&] {
		if (f.loader.isLoading()) f.loader.setActive(true);
	});

	f.loader.setLoading(true);
	QVERIFY(f.loader.isActive());
	QVERIFY(!f.loader.isLoading());
}

void TestLazyLoader::reactivateFromItemChanged() {
	Fixture f;
	auto component = f.ready("a.qml");
	f.loader.setComponent(component.get());

	auto reactivated = false;
	QObject::connect(&f.loader, &LazyLoader::itemChanged, &f.loader, [&] {
		if (reactivated) return;
		reactivated = true;
		f.loader.setActive(false);
		f.loader.setActive(true);
	});

	f.loader.setActive(true);
	QVERIFY(f.loader.isActive());
	QVERIFY(!f.loader.isLoading());
}

void TestLazyLoader::readingItemKeepsPreload() {
	Fixture f;
	auto component = f.loading("a.qml");
	f.loader.setComponent(component.get());

	f.loader.setLoading(true);
	QCOMPARE(f.loader.item(), nullptr);
	f.loader.setLoading(false);
	QVERIFY(!f.loader.isLoading());
	f.settle();
	QVERIFY(!f.loader.isActive());
}

void TestLazyLoader::replaceWhileWaiting() {
	Fixture f;
	auto a = f.loading("a.qml");
	auto b = f.loading("b.qml");
	f.loader.setComponent(a.get());
	f.loader.setActive(true);
	f.loader.setComponent(b.get());

	QTRY_VERIFY(f.loader.isActive());
	QCOMPARE(f.loader.item()->objectName(), "b");
}

void TestLazyLoader::replaceWhileIncubating() {
	Fixture f;
	f.loader.setSource(f.url("a.qml").toString());
	const auto loading = QSignalSpy(&f.loader, &LazyLoader::loadingChanged);
	f.loader.setLoading(true);
	QVERIFY(f.loader.isLoading());
	f.loader.setSource(f.url("b.qml").toString());
	QVERIFY(f.loader.isLoading());

	f.settle();
	QVERIFY(f.loader.isActive());
	QCOMPARE(f.loader.item()->objectName(), "b");
	QCOMPARE(loading.count(), 2);
}

void TestLazyLoader::destroyComponentWhileWaiting() {
	Fixture f;
	auto component = f.loading("a.qml");
	f.loader.setComponent(component.get());
	f.loader.setActive(true);
	component.reset();

	QTRY_VERIFY(!f.loader.isLoading());
	QVERIFY(!f.loader.isActive());
}

void TestLazyLoader::retryAfterFailure() {
	Fixture f;
	QTest::ignoreMessage(QtWarningMsg, "Failed to create LazyLoader component");
	f.loader.setSource(f.url("required.qml").toString());
	f.loader.setActive(true);
	QVERIFY(!f.loader.isActive());
	QVERIFY(!f.loader.isLoading());

	f.loader.setActive(false);
	f.loader.setSource(f.url("a.qml").toString());
	f.loader.setActive(true);
	QVERIFY(f.loader.isActive());
}

void TestLazyLoader::freesSourceComponent() {
	const Fixture f;
	QPointer<QQmlComponent> component;
	{
		LazyLoader loader;
		QQmlEngine::setContextForObject(&loader, f.engine.rootContext());
		loader.reload(nullptr);
		loader.setSource(f.url("a.qml").toString());
		loader.setActive(true);
		component = qmlContext(loader.item()) ? loader.findChild<QQmlComponent*>() : nullptr;
		QVERIFY(component);
	}
	QVERIFY(!component);
}

QTEST_MAIN(TestLazyLoader);
