#pragma once

#include <qcontainerfwd.h>
#include <qdir.h>
#include <qfilesystemwatcher.h>
#include <qhash.h>
#include <qlist.h>
#include <qobject.h>
#include <qqmlengine.h>
#include <qqmlerror.h>
#include <qqmlincubator.h>
#include <qquickwindow.h>
#include <qstring.h>
#include <qtclasshelpermacros.h>
#include <qtimer.h>
#include <qurl.h>

#include "incubator.hpp"
#include "qsintercept.hpp"
#include "scan.hpp"
#include "singleton.hpp"

class RootWrapper;
class QuickshellGlobal;

class EngineGenerationExt {
public:
	EngineGenerationExt() = default;
	virtual ~EngineGenerationExt() = default;
	Q_DISABLE_COPY_MOVE(EngineGenerationExt);
};

class EngineGeneration: public QObject {
	Q_OBJECT;

public:
	explicit EngineGeneration();
	explicit EngineGeneration(const QDir& rootPath, QmlScanner scanner, QString vfsPath);
	~EngineGeneration() override;
	Q_DISABLE_COPY_MOVE(EngineGeneration);

	// assumes root has been initialized, consumes old generation
	// With `hard` nothing of the old one is taken over.
	void onReload(EngineGeneration* old, bool hard = false);
	void setWatchingFiles(bool watching);
	bool setExtraWatchedFiles(const QVector<QString>& files);

	void trackWindowIncubationController(QQuickWindow* window);

	// takes ownership
	void registerExtension(const void* key, EngineGenerationExt* extension);
	EngineGenerationExt* findExtension(const void* key);

	[[nodiscard]] QString relativeUrl(const QUrl& url) const;

	static EngineGeneration* findEngineGeneration(const QQmlEngine* engine);
	static EngineGeneration* findObjectGeneration(const QObject* object);

	// Returns the current generation if there is only one generation,
	// otherwise null.
	static EngineGeneration* currentGeneration();

	// Returns freed heap pages to the system once `object`'s generation has been quiet for a while.
	static void settleLater(const QObject* object);

	RootWrapper* wrapper = nullptr;
	QDir rootPath;
	QmlScanner scanner;
	QString vfsPath;
	QsUrlInterceptor urlInterceptor;
	QsInterceptNetworkAccessManagerFactory interceptNetFactory;
	QQmlEngine* engine = nullptr;
	QObject* root = nullptr;
	SingletonRegistry singletonRegistry;
	QFileSystemWatcher* watcher = nullptr;
	QVector<QString> deletedWatchedFiles;
	QVector<QString> extraWatchedFiles;
	QsIncubationController incubationController;
	bool reloadComplete = false;
	// From when the generation before is gone, which is later than reloadComplete.
	bool postReloadBegun = false;
	QuickshellGlobal* qsgInstance = nullptr;

	void destroy();
	void shutdown();

signals:
	void filesChanged();
	void reloadFinished();
	void firePostReload();

public slots:
	void quit();
	void exit(int code);

private slots:
	void onFileChanged(const QString& name);
	void onDirectoryChanged();
	void onTrackedWindowDestroyed(QObject* object);
	void onEngineWarnings(const QList<QQmlError>& warnings) const;

private:
	void postReload();
	void settle() const;
	void settleSurfaces();
	void updateIncubationMode();
	QVector<QQuickWindow*> trackedWindows;
	QTimer settleTimer;
	QTimer collectionTimer;
	int collectionRetries = 0;
	bool incubationControllersLocked = false;
	QHash<const void*, EngineGenerationExt*> extensions;

	bool destroying = false;
	bool shouldTerminate = false;
	int exitCode = 0;
};
