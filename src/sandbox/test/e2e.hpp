#pragma once

#include <qcolor.h>
#include <qobject.h>
#include <qqmlapplicationengine.h>
#include <qquickwindow.h>
#include <qstring.h>
#include <qtemporarydir.h>
#include <qtmetamacros.h>

#include "support.hpp"

class TestSandbox: public QObject {
	Q_OBJECT;

private slots:
	void initTestCase();
	void cleanupTestCase();
	void cleanup();

	void showsWorkerWindows();
	void contextUpdates();
	void pointerInput();
	void keyboardInput();
	void pressTakenAway();
	void hiddenSurface();
	void popupGrab();
	void copyAndPaste();
	void pasteOnlyOnKey();
	void pasteAfterImage();
	void devices();
	void requests();
	void pendingRequestSize();
	void largeMessages();
	void restartInHandler();
	void stopWhileStarting();
	void endBeforeStart();
	void failedFork();
	void fillResize();
	void fillTakenOver();
	void secondViewer();
	void confinement();
	static void seccompSyncFailure();
	void nestedPaths();
	void writtenByWorker();
	static void eglVendor();
	static void environmentOfPid1();
	void fontConfig();
	static void fifoPaths();
	void persistentHome();
	void sharedHome();
	void folderOfEntry();
	void linkedWritePath();
	void memoryLimit();
	static void memoryForWatches();
	void hostProcesses();
	void largeInput();
	void inputIsOver();
	void slowWorker();
	void heldProcesses();
	void workerOutput();
	void ipcTargets();
	void trackedProcesses();
	void hostPrograms();
	void hostProgramsInScripts();
	void hostProgramPipes();
	void hostProgramSignals();
	void hostProgramFinishes();
	void hostProgramPaths();
	void hostProgramArguments();
	void workerFiles();
	void networkHosts();
	void animatesWithoutGpu();

private:
	[[nodiscard]] QColor pixel(int x, int y) const;
	QString probe(const QString& script);

	QTemporaryDir hostDir;
	QQmlApplicationEngine* engine = nullptr;
	QQuickWindow* window = nullptr;
	QObject* sandbox = nullptr;
	QObject* surface = nullptr;
	Recorder recorder;
};
