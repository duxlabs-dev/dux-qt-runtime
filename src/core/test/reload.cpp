#include "reload.hpp"

#include <qcontainerfwd.h>
#include <qdir.h>
#include <qobject.h>
#include <qqmlengine.h>
#include <qtest.h>
#include <qtestcase.h>

#include "../generation.hpp"
#include "../reload.hpp"
#include "../scan.hpp"

namespace {
class Hook: public PostReloadHook {
public:
	void onPostReload() override { this->ran = true; }
	bool ran = false;
};

class PatientHook: public Hook {
protected:
	[[nodiscard]] bool waitsForOldGeneration() const override { return true; }
};

EngineGeneration* makeGeneration() {
	const auto directory = QDir(QDir::tempPath());
	auto* generation = new EngineGeneration(directory, QmlScanner(directory), QString());
	generation->root = new ReloadPropagator();
	return generation;
}
} // namespace

// What is made from onReloadCompleted can wait for the old configuration to be gone.
void TestReload::hookMadeWhileReloading() {
	auto* before = makeGeneration();
	before->onReload(nullptr);

	auto hook = PatientHook();
	auto ranEarly = false;
	QObject::connect(before, &QObject::destroyed, &hook, [&] { ranEarly = hook.ran; });

	auto* after = makeGeneration();
	after->onReload(before, true);
	QQmlEngine::setContextForObject(&hook, after->engine->rootContext());

	auto other = Hook();
	QQmlEngine::setContextForObject(&other, after->engine->rootContext());
	auto late = PatientHook();
	QQmlEngine::setContextForObject(&late, after->engine->rootContext());

	hook.componentComplete();
	QVERIFY(!hook.ran);
	other.componentComplete();
	QVERIFY(other.ran);
	QTRY_VERIFY(hook.ran);
	QVERIFY(!ranEarly);

	// Nothing is left to wait for.
	late.componentComplete();
	QVERIFY(late.ran);

	after->shutdown();
}

QTEST_MAIN(TestReload);
