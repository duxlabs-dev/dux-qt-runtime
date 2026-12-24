#include "paths.hpp"
#include <cerrno>
#include <tuple>
#include <utility>

#include <qcontainerfwd.h>
#include <qdatastream.h>
#include <qdir.h>
#include <qlogging.h>
#include <qloggingcategory.h>
#include <qstandardpaths.h>
#include <qsystemdetection.h>
#include <qtenvironmentvariables.h>
#include <qtypes.h>
#include <unistd.h>

#ifdef Q_OS_WIN
#include <cstddef>
#include <cstring>
#include <string>
#include <vector>

#include <qt_windows.h> // NOLINT(misc-include-cleaner)
#include <winioctl.h>
#endif

#include "filelock.hpp"
#include "instanceinfo.hpp"
#include "logcat.hpp"

namespace {
QS_LOGGING_CATEGORY(logPaths, "quickshell.paths", QtWarningMsg);

#ifdef Q_OS_WIN

// The windows api is only meant to be included through its umbrella header.
// NOLINTBEGIN(misc-include-cleaner)

// Mount point layout of REPARSE_DATA_BUFFER, which only the driver kit headers declare.
struct JunctionData {
	DWORD tag;
	WORD dataLength;
	WORD reserved;
	WORD substituteNameOffset;
	WORD substituteNameLength;
	WORD printNameOffset;
	WORD printNameLength;
	wchar_t pathBuffer[1]; // NOLINT
};

// A junction, as creating a symlink on windows takes a privilege.
bool linkDir(const QDir& target, const QString& link) {
	QDir().rmdir(link);
	if (!QDir().mkdir(link)) return false;

	auto* handle = CreateFileW(
	    reinterpret_cast<const wchar_t*>(QDir::toNativeSeparators(link).utf16()), // NOLINT
	    GENERIC_WRITE,
	    0,
	    nullptr,
	    OPEN_EXISTING,
	    FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS,
	    nullptr
	);

	if (handle == INVALID_HANDLE_VALUE) return false;

	const auto name = (R"(\??\)" + QDir::toNativeSeparators(target.canonicalPath())).toStdWString();
	const auto nameBytes = name.size() * sizeof(wchar_t);
	const auto headerBytes = offsetof(JunctionData, substituteNameOffset);
	const auto nameOffset = offsetof(JunctionData, pathBuffer);
	// The substitute and the empty print name each end in a NUL.
	const auto totalBytes = nameOffset + nameBytes + 2 * sizeof(wchar_t);

	auto buffer = std::vector<char>(totalBytes);
	auto* data = reinterpret_cast<JunctionData*>(buffer.data()); // NOLINT
	data->tag = IO_REPARSE_TAG_MOUNT_POINT;
	data->dataLength = static_cast<WORD>(totalBytes - headerBytes);
	data->substituteNameLength = static_cast<WORD>(nameBytes);
	data->printNameOffset = static_cast<WORD>(nameBytes + sizeof(wchar_t));
	memcpy(data->pathBuffer, name.c_str(), nameBytes); // NOLINT

	DWORD returned = 0;
	const auto linked = DeviceIoControl(
	    handle,
	    FSCTL_SET_REPARSE_POINT,
	    buffer.data(),
	    static_cast<DWORD>(totalBytes),
	    nullptr,
	    0,
	    &returned,
	    nullptr
	);

	CloseHandle(handle);
	if (!linked) QDir().rmdir(link);
	return linked != 0;
}

// NOLINTEND(misc-include-cleaner)

#else

bool linkDir(const QDir& target, const QString& link) {
	return symlink(target.filesystemCanonicalPath().c_str(), link.toStdString().c_str()) == 0;
}

#endif

} // namespace

QsPaths* QsPaths::instance() {
	static auto* instance = new QsPaths(); // NOLINT
	return instance;
}

void QsPaths::init(
    QString shellId,
    QString pathId,
    QString dataOverride,
    QString stateOverride,
    QString cacheOverride
) {
	auto* instance = QsPaths::instance();
	instance->shellId = std::move(shellId);
	instance->pathId = std::move(pathId);
	instance->shellDataOverride = std::move(dataOverride);
	instance->shellStateOverride = std::move(stateOverride);
	instance->shellCacheOverride = std::move(cacheOverride);
}

QDir QsPaths::crashDir(const QString& id) {
	auto dir = QDir(QStandardPaths::writableLocation(QStandardPaths::CacheLocation));
	dir = QDir(dir.filePath("crashes"));
	dir = QDir(dir.filePath(id));

	return dir;
}

QString QsPaths::basePath(const QString& id) {
	auto path = QsPaths::instance()->baseRunDir()->filePath("by-id");
	path = QDir(path).filePath(id);
	return path;
}

QString QsPaths::ipcPath(const QString& id) {
	return QDir(QsPaths::basePath(id)).filePath("ipc.sock");
}

QDir* QsPaths::baseRunDir() {
	if (this->baseRunState == DirState::Unknown) {
		auto runtimeDir = qEnvironmentVariable("XDG_RUNTIME_DIR");
		if (runtimeDir.isEmpty()) {
#if defined(Q_OS_WIN) || defined(Q_OS_MACOS)
			runtimeDir = QStandardPaths::writableLocation(QStandardPaths::TempLocation);
#else
			runtimeDir = QString("/run/user/%1").arg(getuid());
#endif
			qCInfo(logPaths) << "XDG_RUNTIME_DIR was not set, defaulting to" << runtimeDir;
		}

		this->mBaseRunDir = QDir(runtimeDir);
		this->mBaseRunDir = QDir(this->mBaseRunDir.filePath("quickshell"));
		qCDebug(logPaths) << "Initialized base runtime path:" << this->mBaseRunDir.path();

		if (!this->mBaseRunDir.mkpath(".")) {
			qCCritical(logPaths) << "Could not create base runtime directory at"
			                     << this->mBaseRunDir.path();

			this->baseRunState = DirState::Failed;
		} else {
			this->baseRunState = DirState::Ready;
		}
	}

	if (this->baseRunState == DirState::Failed) return nullptr;
	else return &this->mBaseRunDir;
}

QDir* QsPaths::shellRunDir() {
	if (this->shellRunState == DirState::Unknown) {
		if (auto* baseRunDir = this->baseRunDir()) {
			this->mShellRunDir = QDir(baseRunDir->filePath("by-shell"));
			this->mShellRunDir = QDir(this->mShellRunDir.filePath(this->shellId));

			qCDebug(logPaths) << "Initialized runtime path:" << this->mShellRunDir.path();

			if (!this->mShellRunDir.mkpath(".")) {
				qCCritical(logPaths) << "Could not create runtime directory at"
				                     << this->mShellRunDir.path();
				this->shellRunState = DirState::Failed;
			} else {
				this->shellRunState = DirState::Ready;
			}
		} else {
			qCCritical(logPaths) << "Could not create shell runtime path as it was not possible to "
			                        "create the base runtime path.";

			this->shellRunState = DirState::Failed;
		}
	}

	if (this->shellRunState == DirState::Failed) return nullptr;
	else return &this->mShellRunDir;
}

QDir* QsPaths::instanceRunDir() {
	if (this->instanceRunState == DirState::Unknown) {
		auto* runDir = this->baseRunDir();

		if (!runDir) {
			qCCritical(logPaths) << "Cannot create instance runtime directory as main runtim directory "
			                        "could not be created.";
			this->instanceRunState = DirState::Failed;
		} else {
			auto byIdDir = QDir(runDir->filePath("by-id"));

			this->mInstanceRunDir = byIdDir.filePath(InstanceInfo::CURRENT.instanceId);

			qCDebug(logPaths) << "Initialized instance runtime path:" << this->mInstanceRunDir.path();

			if (!this->mInstanceRunDir.mkpath(".")) {
				qCCritical(logPaths) << "Could not create instance runtime directory at"
				                     << this->mInstanceRunDir.path();
				this->instanceRunState = DirState::Failed;
			} else {
				this->instanceRunState = DirState::Ready;
			}
		}
	}

	if (this->shellRunState == DirState::Failed) return nullptr;
	else return &this->mInstanceRunDir;
}

QDir* QsPaths::shellVfsDir() {
	if (this->shellVfsState == DirState::Unknown) {
		if (auto* baseRunDir = this->baseRunDir()) {
			this->mShellVfsDir = QDir(baseRunDir->filePath("vfs"));
			this->mShellVfsDir = QDir(this->mShellVfsDir.filePath(this->shellId));

			qCDebug(logPaths) << "Initialized runtime vfs path:" << this->mShellVfsDir.path();

			if (!this->mShellVfsDir.mkpath(".")) {
				qCCritical(logPaths) << "Could not create runtime vfs directory at"
				                     << this->mShellVfsDir.path();
				this->shellVfsState = DirState::Failed;
			} else {
				this->shellVfsState = DirState::Ready;
			}
		} else {
			qCCritical(logPaths) << "Could not create shell runtime vfs path as it was not possible to "
			                        "create the base runtime path.";

			this->shellVfsState = DirState::Failed;
		}
	}

	if (this->shellVfsState == DirState::Failed) return nullptr;
	else return &this->mShellVfsDir;
}

void QsPaths::linkRunDir() {
	if (auto* runDir = this->instanceRunDir()) {
		auto pidDir = QDir(this->baseRunDir()->filePath("by-pid"));
		auto* shellDir = this->shellRunDir();

		if (!shellDir) {
			qCCritical(
			    logPaths
			) << "Could not create by-id symlink as the shell runtime path could not be created.";
		} else {
			auto shellPath = shellDir->filePath(runDir->dirName());

			QFile::remove(shellPath);
			if (!linkDir(*runDir, shellPath)) {
				qCCritical(logPaths).nospace()
				    << "Could not create id symlink to " << runDir->path() << " at " << shellPath
				    << " with error code " << errno << ": " << qt_error_string();
			} else {
				qCDebug(logPaths) << "Created shellid symlink" << shellPath << "to instance runtime path"
				                  << runDir->path();
			}
		}

		if (!pidDir.mkpath(".")) {
			qCCritical(logPaths) << "Could not create PID symlink directory.";
		} else {
			auto pidPath = pidDir.filePath(QString::number(getpid()));

			QFile::remove(pidPath);
			if (!linkDir(*runDir, pidPath)) {
				qCCritical(logPaths).nospace()
				    << "Could not create PID symlink to " << runDir->path() << " at " << pidPath
				    << " with error code " << errno << ": " << qt_error_string();
			} else {
				qCDebug(logPaths) << "Created PID symlink" << pidPath << "to instance runtime path"
				                  << runDir->path();
			}
		}
	} else {
		qCCritical(logPaths) << "Could not create PID symlink to runtime directory, as the runtime "
		                        "directory could not be created.";
	}
}

void QsPaths::linkPathDir() {
	if (auto* runDir = this->shellRunDir()) {
		auto pathDir = QDir(this->baseRunDir()->filePath("by-path"));

		if (!pathDir.mkpath(".")) {
			qCCritical(logPaths) << "Could not create path symlink directory.";
			return;
		}

		auto linkPath = pathDir.filePath(this->pathId);

		QFile::remove(linkPath);
		if (!linkDir(*runDir, linkPath)) {
			qCCritical(logPaths).nospace()
			    << "Could not create path symlink to " << runDir->path() << " at " << linkPath
			    << " with error code " << errno << ": " << qt_error_string();
		} else {
			qCDebug(logPaths) << "Created path symlink" << linkPath << "to shell runtime path"
			                  << runDir->path();
		}
	} else {
		qCCritical(logPaths) << "Could not create path symlink to shell runtime directory, as the "
		                        "shell runtime directory could not be created.";
	}
}

QDir QsPaths::shellDataDir() {
	if (this->shellDataState == DirState::Unknown) {
		QDir dir;
		if (this->shellDataOverride.isEmpty()) {
			dir = QDir(QStandardPaths::writableLocation(QStandardPaths::AppDataLocation));
			dir = QDir(dir.filePath("by-shell"));
			dir = QDir(dir.filePath(this->shellId));
		} else {
			auto basedir = QStandardPaths::writableLocation(QStandardPaths::GenericDataLocation);
			dir = QDir(this->shellDataOverride.replace("$BASE", basedir));
		}

		this->mShellDataDir = dir;

		qCDebug(logPaths) << "Initialized data path:" << dir.path();

		if (!dir.mkpath(".")) {
			qCCritical(logPaths) << "Could not create data directory at" << dir.path();

			this->shellDataState = DirState::Failed;
		} else {
			this->shellDataState = DirState::Ready;
		}
	}

	// Returning no path on fail might result in files being written in unintended locations.
	return this->mShellDataDir;
}

QDir QsPaths::shellStateDir() {
	if (this->shellStateState == DirState::Unknown) {
		QDir dir;
		if (this->shellStateOverride.isEmpty()) {
			dir = QDir(QStandardPaths::writableLocation(QStandardPaths::StateLocation));
			dir = QDir(dir.filePath("by-shell"));
			dir = QDir(dir.filePath(this->shellId));
		} else {
			auto basedir = QStandardPaths::writableLocation(QStandardPaths::GenericStateLocation);
			dir = QDir(this->shellStateOverride.replace("$BASE", basedir));
		}
		this->mShellStateDir = dir;

		qCDebug(logPaths) << "Initialized state path:" << dir.path();

		if (!dir.mkpath(".")) {
			qCCritical(logPaths) << "Could not create state directory at" << dir.path();

			this->shellStateState = DirState::Failed;
		} else {
			this->shellStateState = DirState::Ready;
		}
	}

	// Returning no path on fail might result in files being written in unintended locations.
	return this->mShellStateDir;
}

QDir QsPaths::shellCacheDir() {
	if (this->shellCacheState == DirState::Unknown) {
		QDir dir;
		if (this->shellCacheOverride.isEmpty()) {
			dir = QDir(QStandardPaths::writableLocation(QStandardPaths::CacheLocation));
			dir = QDir(dir.filePath("by-shell"));
			dir = QDir(dir.filePath(this->shellId));
		} else {
			auto basedir = QStandardPaths::writableLocation(QStandardPaths::GenericCacheLocation);
			dir = QDir(this->shellCacheOverride.replace("$BASE", basedir));
		}

		this->mShellCacheDir = dir;

		qCDebug(logPaths) << "Initialized cache path:" << dir.path();

		if (!dir.mkpath(".")) {
			qCCritical(logPaths) << "Could not create cache directory at" << dir.path();

			this->shellCacheState = DirState::Failed;
		} else {
			this->shellCacheState = DirState::Ready;
		}
	}

	// Returning no path on fail might result in files being written in unintended locations.
	return this->mShellCacheDir;
}

void QsPaths::createLock() {
	if (auto* runDir = this->instanceRunDir()) {
		auto path = runDir->filePath("instance.lock");
		auto* file = new QFile(path); // leaked

		if (!file->open(QFile::ReadWrite | QFile::Truncate)) {
			qCCritical(logPaths) << "Could not create instance lock at" << path;
			return;
		}

		if (qs::core::tryLockFile(file) != qs::core::FileLockResult::Acquired) {
			qCCritical(logPaths).nospace() << "Could not lock instance lock at " << path
			                               << " with error code " << errno << ": " << qt_error_string();
		} else {
			auto stream = QDataStream(file);
			stream << InstanceInfo::CURRENT;
			file->flush();
			qCDebug(logPaths) << "Created instance lock at" << path;
		}
	} else {
		qCCritical(
		    logPaths
		) << "Could not create instance lock, as the instance runtime directory could not be created.";
	}
}

bool QsPaths::checkLock(const QString& path, InstanceLockInfo* info, bool allowDead) {
	auto file = QFile(QDir(path).filePath("instance.lock"));
	if (!file.open(QFile::ReadOnly)) return false;

	qint64 holderPid = -1;
	const auto isLocked = qs::core::isFileLocked(&file, 0, 0, &holderPid);

	if (!isLocked && !allowDead) return false;

	if (info) {
		auto stream = QDataStream(&file);
		stream >> info->instance;

		if (!isLocked) info->pid = -1;
		else if (holderPid == -1) info->pid = info->instance.pid;
		else info->pid = static_cast<decltype(info->pid)>(holderPid);
	}

	return true;
}

std::tuple<QVector<InstanceLockInfo>, QVector<InstanceLockInfo>, QVector<InstanceLockInfo>>
QsPaths::collectInstances(const QString& path, const QString& display) {
	qCDebug(logPaths) << "Collecting instances from" << path;
	auto liveInstances = QVector<InstanceLockInfo>();
	auto mismatchedInstances = QVector<InstanceLockInfo>();
	auto deadInstances = QVector<InstanceLockInfo>();
	auto dir = QDir(path);

	InstanceLockInfo info;
	for (auto& entry: dir.entryList(QDir::Dirs | QDir::NoDotAndDotDot)) {
		auto path = dir.filePath(entry);

		if (QsPaths::checkLock(path, &info, true)) {
			qCDebug(logPaths).nospace() << "Found instance " << info.instance.instanceId << " (pid "
			                            << info.pid << ") at " << path;

			if (info.pid == -1) {
				deadInstances.push_back(info);
				continue;
			}

			if (!display.isEmpty() && info.instance.display != display) {
				qCDebug(logPaths) << "Skipped instance with mismatched display at" << path;
				mismatchedInstances.push_back(info);
				continue;
			}

			liveInstances.push_back(info);
		} else {
			qCDebug(logPaths) << "Skipped potential instance at" << path;
		}
	}

	return {liveInstances, mismatchedInstances, deadInstances};
}
